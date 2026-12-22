use std::collections::{HashMap, HashSet};
use std::ffi::{CStr, CString, c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use pacer_core::agent_prompt::{AgentPrompt, TargetPlatform};
use pacer_core::break_even::BreakEvenGraph;
use pacer_core::cli::{CliContext, run_cli};
use pacer_core::config::{ConfigError, MeterConfig, PacerConfig};
use pacer_core::dump_formatter::DumpFormatter;
use pacer_core::format::{format_clock, format_percent, format_relative, format_window_label};
use pacer_core::history::UsageHistoryStore;
use pacer_core::models::{MeterId, ProviderState, UsageSample, UsageSnapshot};
use pacer_core::onboarding::{OnboardingGuidance, OnboardingState};
use pacer_core::pace::{Pace, PaceCalculator, PaceLevel};
use pacer_core::payload::PacerPayload;
use pacer_core::presenter::controller::{
    AppController, ControllerInit, ControllerOutcome, PlatformKind, RefreshPlan,
};
use pacer_core::presenter::menu_spec::{MenuSpec, UiAction, UiSnapshot};
use pacer_core::presenter::status_bar::StatusBarSpec;
use pacer_core::presets::claude_parser::ClaudeParser;
use pacer_core::presets::codex_parser::CodexParser;
use pacer_core::providers::ProviderError;
use pacer_core::providers::demo::DemoProvider;
use pacer_core::providers::factory::{ProviderFactory, ProviderFactoryContext};
use pacer_core::providers::script_runner::{CallbackScriptRunner, ScriptRunner};
use pacer_core::providers::store::MeterStore;
use pacer_core::sample_meter::SampleMeterTemplate;
use pacer_core::thinning::{Point2D, Rect2D, segment_intersects_rect, thin_points};
use pacer_core::thresholds::Thresholds;

pub type PacerScriptCallbackFn = Option<
    unsafe extern "C" fn(
        user_data: *mut c_void,
        script_name_utf8: *const c_char,
        args_json_utf8: *const c_char,
        timeout_seconds: f64,
    ) -> *mut c_char,
>;

pub type PacerHostFreeFn = Option<unsafe extern "C" fn(ptr: *mut c_char)>;

static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();

fn runtime() -> &'static tokio::runtime::Runtime {
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("failed to build tokio runtime")
    })
}

#[derive(Serialize)]
struct OkEnvelope<T: Serialize> {
    ok: T,
}

#[derive(Serialize)]
struct ErrDetail<'a> {
    kind: &'a str,
    message: String,
}

#[derive(Serialize)]
struct ErrEnvelope<'a> {
    err: ErrDetail<'a>,
}

fn ok_json<T: Serialize>(value: T) -> *mut c_char {
    match serde_json::to_string(&OkEnvelope { ok: value }) {
        Ok(s) => into_c_string(s),
        Err(e) => err_json("serialize", e.to_string()),
    }
}

fn err_json(kind: &str, message: impl Into<String>) -> *mut c_char {
    let payload = serde_json::to_string(&ErrEnvelope {
        err: ErrDetail {
            kind,
            message: message.into(),
        },
    })
    .unwrap_or_else(|_| r#"{"err":{"kind":"internal","message":"serialization failed"}}"#.to_string());
    into_c_string(payload)
}

fn into_c_string(s: String) -> *mut c_char {
    match CString::new(s) {
        Ok(cs) => cs.into_raw(),
        Err(_) => CString::new(r#"{"err":{"kind":"internal","message":"interior nul byte"}}"#)
            .unwrap()
            .into_raw(),
    }
}

unsafe fn cstr_to_str<'a>(ptr: *const c_char) -> Result<&'a str, &'static str> {
    if ptr.is_null() {
        return Err("null pointer");
    }
    unsafe { CStr::from_ptr(ptr) }
        .to_str()
        .map_err(|_| "invalid utf-8")
}

fn parse_req<T: for<'de> Deserialize<'de>>(ptr: *const c_char) -> Result<T, *mut c_char> {
    let raw = unsafe { cstr_to_str(ptr) }.map_err(|e| err_json("invalid_arg", e))?;
    serde_json::from_str::<T>(raw).map_err(|e| err_json("invalid_json", e.to_string()))
}

fn ffi_catch<F>(f: F) -> *mut c_char
where
    F: FnOnce() -> *mut c_char,
{
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(ptr) => ptr,
        Err(_) => err_json("panic", "Rust FFI panicked"),
    }
}

fn config_error_kind(err: &ConfigError) -> &'static str {
    match err {
        ConfigError::InvalidJson(_) => "invalidJson",
        ConfigError::SecretNotAllowed { .. } => "secretNotAllowed",
        ConfigError::UnsupportedVersion(_) => "unsupportedVersion",
        ConfigError::ValidationFailed(_) => "validationFailed",
        ConfigError::IoError(_) => "ioError",
    }
}

fn provider_error_kind(err: &ProviderError) -> &'static str {
    match err {
        ProviderError::NotConfigured(_) => "notConfigured",
        ProviderError::AuthMissing(_) => "authMissing",
        ProviderError::HttpStatus { .. } => "httpStatus",
        ProviderError::Network(_) => "network",
        ProviderError::CommandFailed(_) => "commandFailed",
        ProviderError::ScriptFailed(_) => "scriptFailed",
        ProviderError::ParseError(_) => "parseError",
        ProviderError::IoError(_) => "ioError",
        ProviderError::SandboxBlocked(_) => "sandboxBlocked",
        ProviderError::Timeout(_) => "timeout",
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ScriptCallbackResult {
    ok_base64: Option<String>,
    err: Option<ScriptCallbackErr>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ScriptCallbackErr {
    kind: Option<String>,
    message: String,
}

#[derive(Clone, Copy)]
struct SendSyncPtr(*mut c_void);
unsafe impl Send for SendSyncPtr {}
unsafe impl Sync for SendSyncPtr {}

fn make_script_runner(
    script_cb: PacerScriptCallbackFn,
    host_free: PacerHostFreeFn,
    script_user_data: *mut c_void,
) -> Option<Arc<dyn ScriptRunner>> {
    let cb = script_cb?;
    let user_data = SendSyncPtr(script_user_data);
    let runner = CallbackScriptRunner::new(Arc::new(move |name, args, timeout| {
        let user_data = user_data;
        let c_name = CString::new(name)
            .map_err(|_| ProviderError::ScriptFailed("invalid script name".to_string()))?;
        let args_json = serde_json::to_string(args)
            .map_err(|e| ProviderError::ScriptFailed(e.to_string()))?;
        let c_args = CString::new(args_json)
            .map_err(|_| ProviderError::ScriptFailed("invalid script args".to_string()))?;
        let ptr = unsafe { cb(user_data.0, c_name.as_ptr(), c_args.as_ptr(), timeout.as_secs_f64()) };
        if ptr.is_null() {
            return Err(ProviderError::ScriptFailed("host script callback returned null".to_string()));
        }
        let raw = unsafe { CStr::from_ptr(ptr) }
            .to_str()
            .map(|s| s.to_string())
            .map_err(|_| ProviderError::ScriptFailed("host script callback returned invalid utf-8".to_string()));
        if let Some(free_fn) = host_free {
            unsafe { free_fn(ptr) };
        }
        let raw = raw?;
        let parsed: ScriptCallbackResult = serde_json::from_str(&raw)
            .map_err(|e| ProviderError::ScriptFailed(format!("invalid callback JSON: {e}")))?;
        if let Some(err) = parsed.err {
            return Err(match err.kind.as_deref() {
                Some("timeout") => ProviderError::Timeout(err.message),
                Some("sandboxBlocked") => ProviderError::SandboxBlocked(err.message),
                _ => ProviderError::ScriptFailed(err.message),
            });
        }
        let b64 = parsed
            .ok_base64
            .ok_or_else(|| ProviderError::ScriptFailed("missing okBase64 in callback result".to_string()))?;
        BASE64
            .decode(b64.as_bytes())
            .map_err(|e| ProviderError::ScriptFailed(format!("invalid base64 from callback: {e}")))
    }));
    Some(Arc::new(runner))
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_string_free(ptr: *mut c_char) {
    if !ptr.is_null() {
        unsafe {
            drop(CString::from_raw(ptr));
        }
    }
}

/* ---------------- Config ---------------- */

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConfigParseReq {
    json_base64: Option<String>,
    json: Option<String>,
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_config_parse(req_json: *const c_char) -> *mut c_char {
    ffi_catch(|| {
        let req: ConfigParseReq = match parse_req(req_json) {
            Ok(r) => r,
            Err(e) => return e,
        };
        let bytes = if let Some(b64) = req.json_base64 {
            match BASE64.decode(b64.as_bytes()) {
                Ok(b) => b,
                Err(e) => return err_json("invalid_base64", e.to_string()),
            }
        } else if let Some(s) = req.json {
            s.into_bytes()
        } else {
            return err_json("invalid_arg", "expected json or jsonBase64");
        };
        match PacerConfig::parse(&bytes) {
            Ok(cfg) => ok_json(cfg),
            Err(e) => err_json(config_error_kind(&e), e.to_string()),
        }
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConfigValidateReq {
    config: PacerConfig,
    sandboxed: bool,
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_config_validate(req_json: *const c_char) -> *mut c_char {
    ffi_catch(|| {
        let req: ConfigValidateReq = match parse_req(req_json) {
            Ok(r) => r,
            Err(e) => return e,
        };
        ok_json(req.config.validate(req.sandboxed))
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConfigEncodeReq {
    config: PacerConfig,
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_config_encode_pretty(req_json: *const c_char) -> *mut c_char {
    ffi_catch(|| {
        let req: ConfigEncodeReq = match parse_req(req_json) {
            Ok(r) => r,
            Err(e) => return e,
        };
        match req.config.encode_pretty() {
            Ok(s) => ok_json(s),
            Err(e) => err_json(config_error_kind(&e), e.to_string()),
        }
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConfigDefaultReq {
    sandboxed: bool,
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_config_default(req_json: *const c_char) -> *mut c_char {
    ffi_catch(|| {
        let req: ConfigDefaultReq = match parse_req(req_json) {
            Ok(r) => r,
            Err(e) => return e,
        };
        ok_json(PacerConfig::default_config(req.sandboxed))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_config_schema() -> *mut c_char {
    ffi_catch(|| ok_json(PacerConfig::json_schema()))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConfigExpandPathReq {
    path: String,
    base_dir: Option<String>,
    home_dir: Option<String>,
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_config_expand_path(req_json: *const c_char) -> *mut c_char {
    ffi_catch(|| {
        let req: ConfigExpandPathReq = match parse_req(req_json) {
            Ok(r) => r,
            Err(e) => return e,
        };
        let base = req.base_dir.as_deref().map(PathBuf::from);
        let home = req.home_dir.as_deref().map(PathBuf::from);
        let expanded = PacerConfig::expand_path(&req.path, base.as_deref(), home.as_deref(), &|k| std::env::var(k).ok());
        ok_json(expanded.to_string_lossy().to_string())
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConfigCheckSecretReq {
    kind: String, // "url" | "inline"
    value: String,
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_config_check_secret(req_json: *const c_char) -> *mut c_char {
    ffi_catch(|| {
        let req: ConfigCheckSecretReq = match parse_req(req_json) {
            Ok(r) => r,
            Err(e) => return e,
        };
        let flagged = match req.kind.as_str() {
            "url" => PacerConfig::url_carries_credentials(&req.value),
            "inline" => PacerConfig::looks_like_inline_secret(&req.value),
            other => return err_json("invalid_arg", format!("unknown secret check kind: {other}")),
        };
        ok_json(flagged)
    })
}

/* ---------------- Payload, Pace, BreakEven, Thinning, Format ---------------- */

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PayloadParseReq {
    data_base64: String,
    meter_id: MeterId,
    default_source: String,
    now: DateTime<Utc>,
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_payload_parse(req_json: *const c_char) -> *mut c_char {
    ffi_catch(|| {
        let req: PayloadParseReq = match parse_req(req_json) {
            Ok(r) => r,
            Err(e) => return e,
        };
        let bytes = match BASE64.decode(req.data_base64.as_bytes()) {
            Ok(b) => b,
            Err(e) => return err_json("invalid_base64", e.to_string()),
        };
        match PacerPayload::parse(&bytes, &req.meter_id, &req.default_source, req.now) {
            Ok(snap) => ok_json(snap),
            Err(e) => err_json("parseError", e.to_string()),
        }
    })
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum PaceEvalReq {
    #[serde(rename_all = "camelCase")]
    Pace {
        used_percent: f64,
        window_seconds: Option<f64>,
        resets_at: Option<DateTime<Utc>>,
        now: DateTime<Utc>,
        thresholds: Option<Thresholds>,
    },
    PaceForSnapshot {
        snapshot: UsageSnapshot,
        now: DateTime<Utc>,
        thresholds: Option<Thresholds>,
    },
    #[serde(rename_all = "camelCase")]
    LevelForState {
        state: Option<ProviderState>,
        now: DateTime<Utc>,
        thresholds: Option<Thresholds>,
    },
    WorstLevel {
        levels: Vec<PaceLevel>,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PaceLevelResp {
    level: PaceLevel,
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_pace_eval(req_json: *const c_char) -> *mut c_char {
    ffi_catch(|| {
        let req: PaceEvalReq = match parse_req(req_json) {
            Ok(r) => r,
            Err(e) => return e,
        };
        match req {
            PaceEvalReq::Pace {
                used_percent,
                window_seconds,
                resets_at,
                now,
                thresholds,
            } => {
                let th = thresholds.unwrap_or_default();
                let pace: Pace = PaceCalculator::pace(used_percent, window_seconds, resets_at, now, &th);
                ok_json(pace)
            }
            PaceEvalReq::PaceForSnapshot {
                snapshot,
                now,
                thresholds,
            } => {
                let th = thresholds.unwrap_or_default();
                ok_json(PaceCalculator::pace_for_snapshot(&snapshot, now, &th))
            }
            PaceEvalReq::LevelForState {
                state,
                now,
                thresholds,
            } => {
                let th = thresholds.unwrap_or_default();
                let level = PaceCalculator::level_for_state(state.as_ref(), now, &th);
                ok_json(PaceLevelResp { level })
            }
            PaceEvalReq::WorstLevel { levels } => {
                let level = levels.into_iter().max_by_key(|l| l.severity()).unwrap_or(PaceLevel::Unknown);
                ok_json(PaceLevelResp { level })
            }
        }
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BreakEvenGraphReq {
    snapshot: UsageSnapshot,
    samples: Vec<UsageSample>,
    now: DateTime<Utc>,
    thresholds: Option<Thresholds>,
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_break_even_graph(req_json: *const c_char) -> *mut c_char {
    ffi_catch(|| {
        let req: BreakEvenGraphReq = match parse_req(req_json) {
            Ok(r) => r,
            Err(e) => return e,
        };
        let th = req.thresholds.unwrap_or_default();
        let graph = BreakEvenGraph::make(&req.snapshot, &req.samples, req.now, &th);
        ok_json(graph)
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BucketSamplesReq {
    samples: Vec<UsageSample>,
    window_start: DateTime<Utc>,
    interval_seconds: f64,
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_break_even_bucket_samples(req_json: *const c_char) -> *mut c_char {
    ffi_catch(|| {
        let req: BucketSamplesReq = match parse_req(req_json) {
            Ok(r) => r,
            Err(e) => return e,
        };
        let pts: Vec<UsageSample> = BreakEvenGraph::bucket_samples(
            &req.samples,
            req.window_start,
            req.interval_seconds,
        );
        ok_json(pts)
    })
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum ThinPointsReq {
    #[serde(rename_all = "camelCase")]
    Thin {
        points: Vec<Point2D>,
        target_spacing: f64,
        min_gap: f64,
    },
    SegmentIntersectsRect {
        p0: Point2D,
        p1: Point2D,
        rect: Rect2D,
    },
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_thin_points(req_json: *const c_char) -> *mut c_char {
    ffi_catch(|| {
        let req: ThinPointsReq = match parse_req(req_json) {
            Ok(r) => r,
            Err(e) => return e,
        };
        match req {
            ThinPointsReq::Thin {
                points,
                target_spacing,
                min_gap,
            } => ok_json(thin_points(&points, target_spacing, min_gap)),
            ThinPointsReq::SegmentIntersectsRect { p0, p1, rect } => {
                ok_json(segment_intersects_rect(p0, p1, rect))
            }
        }
    })
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum FormatReq {
    Percent { value: Option<f64> },
    WindowLabel { seconds: Option<f64> },
    Relative { date: DateTime<Utc>, now: DateTime<Utc> },
    #[serde(rename_all = "camelCase")]
    Clock { date: DateTime<Utc>, now: DateTime<Utc>, local_offset_secs: i32 },
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_format(req_json: *const c_char) -> *mut c_char {
    ffi_catch(|| {
        let req: FormatReq = match parse_req(req_json) {
            Ok(r) => r,
            Err(e) => return e,
        };
        let out = match req {
            FormatReq::Percent { value } => format_percent(value),
            FormatReq::WindowLabel { seconds } => format_window_label(seconds),
            FormatReq::Relative { date, now } => format_relative(date, now),
            FormatReq::Clock {
                date,
                now,
                local_offset_secs,
            } => format_clock(date, now, local_offset_secs),
        };
        ok_json(out)
    })
}

/* ---------------- Onboarding, Prompt, SampleMeter, Dump, Presets ---------------- */

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OnboardingReq {
    config: PacerConfig,
    sandboxed: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OnboardingResp {
    state: OnboardingState,
    guidance: Option<OnboardingGuidance>,
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_onboarding_guidance(req_json: *const c_char) -> *mut c_char {
    ffi_catch(|| {
        let req: OnboardingReq = match parse_req(req_json) {
            Ok(r) => r,
            Err(e) => return e,
        };
        let state = OnboardingState::from_config(&req.config);
        let guidance = OnboardingGuidance::make(state, req.sandboxed);
        ok_json(OnboardingResp { state, guidance })
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AgentPromptReq {
    sandboxed: bool,
    config_path: String,
    scripts_dir_path: Option<String>,
    app_binary_path: String,
    platform: Option<PlatformKind>,
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_agent_prompt(req_json: *const c_char) -> *mut c_char {
    ffi_catch(|| {
        let req: AgentPromptReq = match parse_req(req_json) {
            Ok(r) => r,
            Err(e) => return e,
        };
        let target = req
            .platform
            .map(PlatformKind::to_target_platform)
            .unwrap_or_else(TargetPlatform::current);
        let prompt = AgentPrompt::render(
            req.sandboxed,
            &req.config_path,
            req.scripts_dir_path.as_deref(),
            &req.app_binary_path,
            target,
        );
        ok_json(prompt)
    })
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum SampleMeterReq {
    MeterConfig,
    Upsert { config: PacerConfig },
    PayloadJson { now: DateTime<Utc> },
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_sample_meter(req_json: *const c_char) -> *mut c_char {
    ffi_catch(|| {
        let req: SampleMeterReq = match parse_req(req_json) {
            Ok(r) => r,
            Err(e) => return e,
        };
        match req {
            SampleMeterReq::MeterConfig => ok_json(SampleMeterTemplate::meter_config()),
            SampleMeterReq::Upsert { config } => {
                ok_json(SampleMeterTemplate::upserting_sample_meter(&config))
            }
            SampleMeterReq::PayloadJson { now } => match SampleMeterTemplate::payload_json(now) {
                Ok(s) => ok_json(s),
                Err(e) => err_json("serialize", e.to_string()),
            },
        }
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DumpFormatReq {
    meter: MeterConfig,
    snapshot: Option<UsageSnapshot>,
    error: Option<String>,
    now: DateTime<Utc>,
    thresholds: Option<Thresholds>,
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_dump_format(req_json: *const c_char) -> *mut c_char {
    ffi_catch(|| {
        let req: DumpFormatReq = match parse_req(req_json) {
            Ok(r) => r,
            Err(e) => return e,
        };
        let th = req.thresholds.unwrap_or_default();
        let line = match (&req.snapshot, &req.error) {
            (Some(s), _) => DumpFormatter::line(&req.meter, Ok(s), req.now, &th),
            (None, Some(err)) => DumpFormatter::line(&req.meter, Err(err.as_str()), req.now, &th),
            (None, None) => DumpFormatter::line(&req.meter, Err("no snapshot"), req.now, &th),
        };
        ok_json(line)
    })
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum PresetParseReq {
    #[serde(rename_all = "camelCase")]
    ClaudeCredentials { data_base64: String },
    #[serde(rename_all = "camelCase")]
    ClaudeUsage { data_base64: String, meter_id: MeterId, now: DateTime<Utc> },
    #[serde(rename_all = "camelCase")]
    CodexAuth { data_base64: String },
    #[serde(rename_all = "camelCase")]
    CodexWhamUsage { data_base64: String, meter_id: MeterId, now: DateTime<Utc> },
    CodexJwtExpiry { jwt: String },
    #[serde(rename_all = "camelCase")]
    CodexSessionLine { line: String, meter_id: MeterId, #[serde(default)] now: Option<DateTime<Utc>> },
    #[serde(rename_all = "camelCase")]
    CodexSessionLog { data_base64: String, meter_id: MeterId, #[serde(default)] now: Option<DateTime<Utc>> },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeCredentialsDto {
    access_token: String,
    expires_at: Option<DateTime<Utc>>,
    subscription_type: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CodexAuthDto {
    access_token: String,
    account_id: Option<String>,
    expires_at: Option<DateTime<Utc>>,
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_preset_parse(req_json: *const c_char) -> *mut c_char {
    ffi_catch(|| {
        let req: PresetParseReq = match parse_req(req_json) {
            Ok(r) => r,
            Err(e) => return e,
        };
        match req {
            PresetParseReq::ClaudeCredentials { data_base64 } => {
                let bytes = match BASE64.decode(data_base64.as_bytes()) {
                    Ok(b) => b,
                    Err(e) => return err_json("invalid_base64", e.to_string()),
                };
                match ClaudeParser::parse_credentials(&bytes) {
                    Ok(c) => ok_json(ClaudeCredentialsDto {
                        access_token: c.access_token,
                        expires_at: c.expires_at,
                        subscription_type: c.subscription_type,
                    }),
                    Err(e) => err_json(provider_error_kind(&e), e.to_string()),
                }
            }
            PresetParseReq::ClaudeUsage {
                data_base64,
                meter_id,
                now,
            } => {
                let bytes = match BASE64.decode(data_base64.as_bytes()) {
                    Ok(b) => b,
                    Err(e) => return err_json("invalid_base64", e.to_string()),
                };
                match ClaudeParser::parse_usage(&bytes, &meter_id, now) {
                    Ok(snap) => ok_json(snap),
                    Err(e) => err_json(provider_error_kind(&e), e.to_string()),
                }
            }
            PresetParseReq::CodexAuth { data_base64 } => {
                let bytes = match BASE64.decode(data_base64.as_bytes()) {
                    Ok(b) => b,
                    Err(e) => return err_json("invalid_base64", e.to_string()),
                };
                match CodexParser::parse_auth(&bytes) {
                    Ok(a) => ok_json(CodexAuthDto {
                        access_token: a.access_token,
                        account_id: a.account_id,
                        expires_at: a.expires_at,
                    }),
                    Err(e) => err_json(provider_error_kind(&e), e.to_string()),
                }
            }
            PresetParseReq::CodexWhamUsage {
                data_base64,
                meter_id,
                now,
            } => {
                let bytes = match BASE64.decode(data_base64.as_bytes()) {
                    Ok(b) => b,
                    Err(e) => return err_json("invalid_base64", e.to_string()),
                };
                match CodexParser::parse_wham_usage(&bytes, &meter_id, now) {
                    Ok(snap) => ok_json(snap),
                    Err(e) => err_json(provider_error_kind(&e), e.to_string()),
                }
            }
            PresetParseReq::CodexJwtExpiry { jwt } => ok_json(CodexParser::jwt_expiry(&jwt)),
            PresetParseReq::CodexSessionLine { line, meter_id, now } => {
                ok_json(CodexParser::parse_session_line(&line, &meter_id, now.unwrap_or_else(Utc::now)))
            }
            PresetParseReq::CodexSessionLog {
                data_base64,
                meter_id,
                now,
            } => {
                let bytes = match BASE64.decode(data_base64.as_bytes()) {
                    Ok(b) => b,
                    Err(e) => return err_json("invalid_base64", e.to_string()),
                };
                let text = String::from_utf8_lossy(&bytes);
                ok_json(CodexParser::parse_session_log(&text, &meter_id, now.unwrap_or_else(Utc::now)))
            }
        }
    })
}

/* ---------------- CLI & Demo Preview ---------------- */

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CliRunReq {
    args: Vec<String>,
    app_version: Option<String>,
    app_binary_path: Option<String>,
    scripts_dir_path: Option<String>,
    default_sandboxed: bool,
    platform: Option<PlatformKind>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CliOutcomeDto {
    handled: bool,
    exit_code: i32,
    stdout: String,
    stderr: String,
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_cli_run(req_json: *const c_char) -> *mut c_char {
    ffi_catch(|| {
        let req: CliRunReq = match parse_req(req_json) {
            Ok(r) => r,
            Err(e) => return e,
        };
        let mut ctx = CliContext::default();
        if let Some(v) = req.app_version {
            ctx.app_version = v;
        }
        if let Some(p) = req.app_binary_path {
            ctx.app_binary_path = p;
        }
        if req.scripts_dir_path.is_some() {
            ctx.scripts_dir_path = req.scripts_dir_path;
        }
        ctx.default_sandboxed = req.default_sandboxed;
        if let Some(p) = req.platform {
            ctx.platform = p.to_target_platform();
        }
        let outcome = run_cli(&req.args, &ctx);
        ok_json(CliOutcomeDto {
            handled: outcome.handled,
            exit_code: outcome.exit_code,
            stdout: outcome.stdout,
            stderr: outcome.stderr,
        })
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DemoPreviewReq {
    now: Option<DateTime<Utc>>,
    local_offset_secs: Option<i32>,
    include_onboarding: Option<bool>,
    sandboxed: Option<bool>,
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_demo_preview_snapshot(req_json: *const c_char) -> *mut c_char {
    ffi_catch(|| {
        let req: DemoPreviewReq = match parse_req(req_json) {
            Ok(r) => r,
            Err(e) => return e,
        };
        let now = req.now.unwrap_or_else(Utc::now);
        let local_offset_secs = req.local_offset_secs.unwrap_or(0);
        let sandboxed = req.sandboxed.unwrap_or(false);
        let include_onboarding = req.include_onboarding.unwrap_or(false);

        let mut cfg = PacerConfig::default_config(sandboxed);
        if !include_onboarding {
            cfg.demo_mode = Some(true);
        } else {
            cfg.demo_mode = Some(false);
            cfg.meters = Vec::new();
        }
        let thresholds = cfg.resolved_thresholds();

        let mut states = HashMap::new();
        let mut samples = HashMap::new();
        if !include_onboarding {
            for meter in cfg.effective_meters() {
                let profile = meter.source.profile.as_deref().unwrap_or("onPace");
                let snap = DemoProvider::snapshot(&meter.id, profile, now);
                samples.insert(meter.id.clone(), snap.historical_samples.clone());
                states.insert(
                    meter.id.clone(),
                    ProviderState {
                        snapshot: Some(snap),
                        error: None,
                        last_attempt: Some(now),
                    },
                );
            }
        }

        let status_bar = StatusBarSpec::build(&cfg, &states, sandboxed, now, &thresholds);
        let menu = MenuSpec::build(
            &states,
            &samples,
            &cfg,
            None,
            None,
            sandboxed,
            false,
            now,
            local_offset_secs,
            &thresholds,
        );
        ok_json(UiSnapshot {
            status_bar,
            menu,
            refresh_interval_seconds: thresholds.refresh_interval,
            config_path: String::new(),
            is_demo_mode: cfg.is_demo_mode(),
            widget_enabled: cfg.is_enabled(),
        })
    })
}

/* ---------------- Opaque History Handle ---------------- */

pub struct PacerHistoryHandle {
    store: UsageHistoryStore,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HistoryInitReq {
    file_path: Option<String>,
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_history_new(init_json: *const c_char) -> *mut PacerHistoryHandle {
    let res = catch_unwind(AssertUnwindSafe(|| {
        let req: HistoryInitReq = match unsafe { cstr_to_str(init_json) } {
            Ok(s) => serde_json::from_str(s).unwrap_or(HistoryInitReq { file_path: None }),
            Err(_) => HistoryInitReq { file_path: None },
        };
        let path = req.file_path.map(PathBuf::from);
        Box::into_raw(Box::new(PacerHistoryHandle {
            store: UsageHistoryStore::new(path),
        }))
    }));
    res.unwrap_or(std::ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_history_free(handle: *mut PacerHistoryHandle) {
    if !handle.is_null() {
        unsafe {
            drop(Box::from_raw(handle));
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum HistoryCallReq {
    Record {
        snapshot: UsageSnapshot,
        now: DateTime<Utc>,
    },
    #[serde(rename_all = "camelCase")]
    Samples {
        meter_id: MeterId,
        snapshot: UsageSnapshot,
    },
    #[serde(rename_all = "camelCase")]
    FallbackSnapshot {
        meter_id: MeterId,
    },
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_history_call(
    handle: *mut PacerHistoryHandle,
    req_json: *const c_char,
) -> *mut c_char {
    ffi_catch(|| {
        if handle.is_null() {
            return err_json("null_handle", "PacerHistoryHandle is null");
        }
        let h = unsafe { &*handle };
        let req: HistoryCallReq = match parse_req(req_json) {
            Ok(r) => r,
            Err(e) => return e,
        };
        match req {
            HistoryCallReq::Record { snapshot, now } => {
                h.store.record(&snapshot, now);
                ok_json(true)
            }
            HistoryCallReq::Samples { meter_id, snapshot } => {
                ok_json(h.store.samples(&meter_id, &snapshot))
            }
            HistoryCallReq::FallbackSnapshot { meter_id } => {
                ok_json(h.store.fallback_snapshot(&meter_id))
            }
        }
    })
}

/* ---------------- Opaque MeterStore Handle ---------------- */

pub struct PacerStoreHandle {
    store: Mutex<MeterStore>,
    script_runner: Option<Arc<dyn ScriptRunner>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoreInitReq {
    config: PacerConfig,
    history_path: Option<String>,
    config_base_dir: Option<String>,
    sandboxed: bool,
    local_offset_secs: Option<i32>,
}

fn build_context(
    config_base_dir: Option<&str>,
    sandboxed: bool,
    thresholds: Thresholds,
    local_offset_secs: i32,
    script_runner: Option<Arc<dyn ScriptRunner>>,
) -> ProviderFactoryContext {
    let mut ctx = ProviderFactoryContext::new(
        config_base_dir.map(PathBuf::from),
        sandboxed,
        thresholds,
    );
    ctx.local_offset_secs = local_offset_secs;
    if let Some(sr) = script_runner {
        ctx = ctx.with_script_runner(sr);
    }
    ctx
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_store_new(
    init_json: *const c_char,
    script_cb: PacerScriptCallbackFn,
    host_free: PacerHostFreeFn,
    script_user_data: *mut c_void,
) -> *mut PacerStoreHandle {
    let res = catch_unwind(AssertUnwindSafe(|| {
        let raw = match unsafe { cstr_to_str(init_json) } {
            Ok(s) => s,
            Err(_) => return std::ptr::null_mut(),
        };
        let req: StoreInitReq = match serde_json::from_str(raw) {
            Ok(r) => r,
            Err(_) => return std::ptr::null_mut(),
        };
        let script_runner = make_script_runner(script_cb, host_free, script_user_data);
        let ctx = build_context(
            req.config_base_dir.as_deref(),
            req.sandboxed,
            req.config.resolved_thresholds(),
            req.local_offset_secs.unwrap_or(0),
            script_runner.clone(),
        );
        let history = Arc::new(UsageHistoryStore::new(req.history_path.map(PathBuf::from)));
        let store = MeterStore::new(&req.config, history, ProviderFactory, &ctx);
        Box::into_raw(Box::new(PacerStoreHandle {
            store: Mutex::new(store),
            script_runner,
        }))
    }));
    res.unwrap_or(std::ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_store_free(handle: *mut PacerStoreHandle) {
    if !handle.is_null() {
        unsafe {
            drop(Box::from_raw(handle));
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoreApplyConfigReq {
    config: PacerConfig,
    config_base_dir: Option<String>,
    sandboxed: bool,
    local_offset_secs: Option<i32>,
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_store_apply_config(
    handle: *mut PacerStoreHandle,
    req_json: *const c_char,
) -> *mut c_char {
    ffi_catch(|| {
        if handle.is_null() {
            return err_json("null_handle", "PacerStoreHandle is null");
        }
        let h = unsafe { &*handle };
        let req: StoreApplyConfigReq = match parse_req(req_json) {
            Ok(r) => r,
            Err(e) => return e,
        };
        let ctx = build_context(
            req.config_base_dir.as_deref(),
            req.sandboxed,
            req.config.resolved_thresholds(),
            req.local_offset_secs.unwrap_or(0),
            h.script_runner.clone(),
        );
        let mut store = h.store.lock().unwrap_or_else(|e| e.into_inner());
        store.apply_config(&req.config, &ctx);
        ok_json(true)
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoreRefreshReq {
    meter_ids: Option<Vec<MeterId>>,
    now: DateTime<Utc>,
    force: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StoreSnapshotStateResp {
    meters: Vec<MeterConfig>,
    states: HashMap<String, ProviderState>,
    samples: HashMap<String, Vec<UsageSample>>,
    is_refreshing: bool,
}

fn store_state_resp(store: &MeterStore) -> StoreSnapshotStateResp {
    let states = store
        .states
        .iter()
        .map(|(k, v)| (k.as_str().to_string(), v.clone()))
        .collect();
    let samples = store
        .all_samples()
        .into_iter()
        .map(|(k, v)| (k.as_str().to_string(), v))
        .collect();
    StoreSnapshotStateResp {
        meters: store.meters.clone(),
        states,
        samples,
        is_refreshing: store.is_refreshing(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_store_refresh(
    handle: *mut PacerStoreHandle,
    req_json: *const c_char,
) -> *mut c_char {
    ffi_catch(|| {
        if handle.is_null() {
            return err_json("null_handle", "PacerStoreHandle is null");
        }
        let h = unsafe { &*handle };
        let req: StoreRefreshReq = match parse_req(req_json) {
            Ok(r) => r,
            Err(e) => return e,
        };
        let ids_set: Option<HashSet<MeterId>> = req.meter_ids.map(|v| v.into_iter().collect());
        let mut store = h.store.lock().unwrap_or_else(|e| e.into_inner());
        runtime().block_on(store.refresh(ids_set.as_ref(), req.now, req.force));
        ok_json(store_state_resp(&store))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_store_snapshot_state(
    handle: *mut PacerStoreHandle,
    _req_json: *const c_char,
) -> *mut c_char {
    ffi_catch(|| {
        if handle.is_null() {
            return err_json("null_handle", "PacerStoreHandle is null");
        }
        let h = unsafe { &*handle };
        let store = h.store.lock().unwrap_or_else(|e| e.into_inner());
        ok_json(store_state_resp(&store))
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProviderFetchOnceReq {
    meter: MeterConfig,
    config_base_dir: Option<String>,
    sandboxed: bool,
    thresholds: Option<Thresholds>,
    local_offset_secs: Option<i32>,
    now: DateTime<Utc>,
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_provider_fetch_once(
    req_json: *const c_char,
    script_cb: PacerScriptCallbackFn,
    host_free: PacerHostFreeFn,
    script_user_data: *mut c_void,
) -> *mut c_char {
    ffi_catch(|| {
        let req: ProviderFetchOnceReq = match parse_req(req_json) {
            Ok(r) => r,
            Err(e) => return e,
        };
        let script_runner = make_script_runner(script_cb, host_free, script_user_data);
        let ctx = build_context(
            req.config_base_dir.as_deref(),
            req.sandboxed,
            req.thresholds.unwrap_or_default(),
            req.local_offset_secs.unwrap_or(0),
            script_runner,
        );
        let provider = ProviderFactory.make_provider(&req.meter, &ctx);
        match runtime().block_on(provider.fetch(req.now)) {
            Ok(snap) => ok_json(snap),
            Err(e) => err_json(provider_error_kind(&e), e.to_string()),
        }
    })
}

/* ---------------- Opaque AppController Handle ---------------- */

pub struct PacerControllerHandle {
    controller: Mutex<AppController>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ControllerInitReq {
    config_path: String,
    history_path: Option<String>,
    scripts_dir: Option<String>,
    app_binary_path: String,
    platform: PlatformKind,
    login_item_enabled: bool,
    local_offset_secs: i32,
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_controller_new(
    init_json: *const c_char,
    script_cb: PacerScriptCallbackFn,
    host_free: PacerHostFreeFn,
    script_user_data: *mut c_void,
) -> *mut PacerControllerHandle {
    let res = catch_unwind(AssertUnwindSafe(|| {
        let raw = match unsafe { cstr_to_str(init_json) } {
            Ok(s) => s,
            Err(_) => return std::ptr::null_mut(),
        };
        let req: ControllerInitReq = match serde_json::from_str(raw) {
            Ok(r) => r,
            Err(_) => return std::ptr::null_mut(),
        };
        let script_runner = make_script_runner(script_cb, host_free, script_user_data);
        let init = ControllerInit {
            config_path: PathBuf::from(req.config_path),
            history_path: req.history_path.map(PathBuf::from),
            scripts_dir: req.scripts_dir.map(PathBuf::from),
            app_binary_path: req.app_binary_path,
            platform: req.platform,
            login_item_enabled: req.login_item_enabled,
            local_offset_secs: req.local_offset_secs,
        };
        let ctrl = AppController::new_with_script_runner(init, script_runner);
        Box::into_raw(Box::new(PacerControllerHandle {
            controller: Mutex::new(ctrl),
        }))
    }));
    res.unwrap_or(std::ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_controller_free(handle: *mut PacerControllerHandle) {
    if !handle.is_null() {
        unsafe {
            drop(Box::from_raw(handle));
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NowReq {
    now: Option<DateTime<Utc>>,
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_controller_snapshot(
    handle: *mut PacerControllerHandle,
    req_json: *const c_char,
) -> *mut c_char {
    ffi_catch(|| {
        if handle.is_null() {
            return err_json("null_handle", "PacerControllerHandle is null");
        }
        let now = if req_json.is_null() {
            Utc::now()
        } else {
            let req: NowReq = match parse_req(req_json) {
                Ok(r) => r,
                Err(e) => return e,
            };
            req.now.unwrap_or_else(Utc::now)
        };
        let h = unsafe { &*handle };
        let ctrl = h.controller.lock().unwrap_or_else(|e| e.into_inner());
        ok_json(ctrl.snapshot(now))
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HandleActionReq {
    action: UiAction,
    now: Option<DateTime<Utc>>,
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_controller_handle_action(
    handle: *mut PacerControllerHandle,
    req_json: *const c_char,
) -> *mut c_char {
    ffi_catch(|| {
        if handle.is_null() {
            return err_json("null_handle", "PacerControllerHandle is null");
        }
        let req: HandleActionReq = match parse_req(req_json) {
            Ok(r) => r,
            Err(e) => return e,
        };
        let h = unsafe { &*handle };
        let mut ctrl = h.controller.lock().unwrap_or_else(|e| e.into_inner());
        let outcome: ControllerOutcome = ctrl.handle_action(req.action, req.now.unwrap_or_else(Utc::now));
        ok_json(outcome)
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ControllerRefreshReq {
    plan: RefreshPlan,
    now: Option<DateTime<Utc>>,
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_controller_refresh(
    handle: *mut PacerControllerHandle,
    req_json: *const c_char,
) -> *mut c_char {
    ffi_catch(|| {
        if handle.is_null() {
            return err_json("null_handle", "PacerControllerHandle is null");
        }
        let req: ControllerRefreshReq = match parse_req(req_json) {
            Ok(r) => r,
            Err(e) => return e,
        };
        let now = req.now.unwrap_or_else(Utc::now);
        let h = unsafe { &*handle };
        let due = {
            let mut ctrl = h.controller.lock().unwrap_or_else(|e| e.into_inner());
            ctrl.begin_refresh(req.plan, now)
        };
        if due.is_empty() {
            let ctrl = h.controller.lock().unwrap_or_else(|e| e.into_inner());
            return ok_json(ctrl.snapshot(now));
        }
        let results = runtime().block_on(MeterStore::execute_refresh_tasks(due, now));
        let mut ctrl = h.controller.lock().unwrap_or_else(|e| e.into_inner());
        let snap = ctrl.finish_refresh(results, now);
        ok_json(snap)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_controller_reload_config(
    handle: *mut PacerControllerHandle,
    req_json: *const c_char,
) -> *mut c_char {
    ffi_catch(|| {
        if handle.is_null() {
            return err_json("null_handle", "PacerControllerHandle is null");
        }
        let now = if req_json.is_null() {
            Utc::now()
        } else {
            let req: NowReq = match parse_req(req_json) {
                Ok(r) => r,
                Err(e) => return e,
            };
            req.now.unwrap_or_else(Utc::now)
        };
        let h = unsafe { &*handle };
        let mut ctrl = h.controller.lock().unwrap_or_else(|e| e.into_inner());
        ok_json(ctrl.reload_config_from_disk(now))
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetConfigPathReq {
    config_path: String,
    now: Option<DateTime<Utc>>,
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_controller_set_config_path(
    handle: *mut PacerControllerHandle,
    req_json: *const c_char,
) -> *mut c_char {
    ffi_catch(|| {
        if handle.is_null() {
            return err_json("null_handle", "PacerControllerHandle is null");
        }
        let req: SetConfigPathReq = match parse_req(req_json) {
            Ok(r) => r,
            Err(e) => return e,
        };
        let h = unsafe { &*handle };
        let mut ctrl = h.controller.lock().unwrap_or_else(|e| e.into_inner());
        ok_json(ctrl.set_config_path(PathBuf::from(req.config_path), req.now.unwrap_or_else(Utc::now)))
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetLoginResultReq {
    enabled: bool,
    error: Option<String>,
    now: Option<DateTime<Utc>>,
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_controller_set_login_result(
    handle: *mut PacerControllerHandle,
    req_json: *const c_char,
) -> *mut c_char {
    ffi_catch(|| {
        if handle.is_null() {
            return err_json("null_handle", "PacerControllerHandle is null");
        }
        let req: SetLoginResultReq = match parse_req(req_json) {
            Ok(r) => r,
            Err(e) => return e,
        };
        let h = unsafe { &*handle };
        let mut ctrl = h.controller.lock().unwrap_or_else(|e| e.into_inner());
        ok_json(ctrl.set_login_item_result(req.enabled, req.error, req.now.unwrap_or_else(Utc::now)))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn pacer_controller_clear_banner(
    handle: *mut PacerControllerHandle,
    req_json: *const c_char,
) -> *mut c_char {
    ffi_catch(|| {
        if handle.is_null() {
            return err_json("null_handle", "PacerControllerHandle is null");
        }
        let now = if req_json.is_null() {
            Utc::now()
        } else {
            let req: NowReq = match parse_req(req_json) {
                Ok(r) => r,
                Err(e) => return e,
            };
            req.now.unwrap_or_else(Utc::now)
        };
        let h = unsafe { &*handle };
        let mut ctrl = h.controller.lock().unwrap_or_else(|e| e.into_inner());
        ok_json(ctrl.clear_banner(now))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pacer_core::presenter::menu_spec::MenuItemSpec;
    use serde_json::Value;
    use std::fs;

    fn take_string(ptr: *mut c_char) -> String {
        assert!(!ptr.is_null());
        let s = unsafe { CStr::from_ptr(ptr) }.to_str().unwrap().to_string();
        pacer_string_free(ptr);
        s
    }

    #[test]
    fn config_parse_and_secret_guard_round_trip() {
        let valid = PacerConfig::default_config(false).encode_pretty().unwrap();
        let req = serde_json::json!({ "json": valid }).to_string();
        let c_req = CString::new(req).unwrap();
        let resp: Value = serde_json::from_str(&take_string(pacer_config_parse(c_req.as_ptr()))).unwrap();
        assert!(resp.get("ok").is_some());

        let bad_req = serde_json::json!({
            "json": r#"{"version":1,"meters":[{"id":"m1","name":"M1","source":{"type":"http","url":"https://user:pass@example.com"}}]}"#
        })
        .to_string();
        let c_bad = CString::new(bad_req).unwrap();
        let err_resp: Value = serde_json::from_str(&take_string(pacer_config_parse(c_bad.as_ptr()))).unwrap();
        assert_eq!(err_resp["err"]["kind"], "secretNotAllowed");
    }

    #[test]
    fn thin_points_round_trip() {
        let req = serde_json::json!({
            "op": "thin",
            "points": [
                {"x": 0.0, "y": 0.0},
                {"x": 1.0, "y": 0.0},
                {"x": 2.0, "y": 0.0},
                {"x": 3.0, "y": 0.0},
                {"x": 10.0, "y": 0.0}
            ],
            "targetSpacing": 5.0,
            "minGap": 2.0
        })
        .to_string();
        let c_req = CString::new(req).unwrap();
        let resp: Value = serde_json::from_str(&take_string(pacer_thin_points(c_req.as_ptr()))).unwrap();
        let pts = resp["ok"].as_array().unwrap();
        assert!(pts.len() >= 2);
        assert_eq!(pts.first().unwrap()["x"], 0.0);
        assert_eq!(pts.last().unwrap()["x"], 10.0);
    }

    #[test]
    fn controller_ffi_broken_config_guard_and_demo_mode() {
        let dir = std::env::temp_dir().join(format!("pacer-ffi-ctrl-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let cfg_path = dir.join("config.json");
        fs::write(&cfg_path, "{ broken json").unwrap();

        let init = serde_json::json!({
            "configPath": cfg_path.to_string_lossy(),
            "historyPath": null,
            "scriptsDir": null,
            "appBinaryPath": "/usr/local/bin/pacer",
            "platform": "macOSDirect",
            "loginItemEnabled": false,
            "localOffsetSecs": 0
        })
        .to_string();
        let c_init = CString::new(init).unwrap();
        let handle = pacer_controller_new(c_init.as_ptr(), None, None, std::ptr::null_mut());
        assert!(!handle.is_null());

        // Broken config blocks ToggleDemoMode and keeps file untouched
        let toggle_req = CString::new(r#"{"action":{"kind":"toggleDemoMode"}}"#).unwrap();
        let outcome_str = take_string(pacer_controller_handle_action(handle, toggle_req.as_ptr()));
        let outcome_val: Value = serde_json::from_str(&outcome_str).unwrap();
        let outcome: ControllerOutcome = serde_json::from_value(outcome_val["ok"].clone()).unwrap();
        assert_eq!(outcome.refresh, RefreshPlan::None);
        assert!(outcome.snapshot.menu.items.iter().any(|item| {
            matches!(item, MenuItemSpec::Banner { text, .. } if text.contains("config.json has an error"))
        }));
        assert_eq!(fs::read_to_string(&cfg_path).unwrap(), "{ broken json");

        // Fix config on disk and reload
        PacerConfig::default_config(false).save(&cfg_path).unwrap();
        let reload_str = take_string(pacer_controller_reload_config(handle, std::ptr::null()));
        let reload_val: Value = serde_json::from_str(&reload_str).unwrap();
        assert!(reload_val.get("ok").is_some());

        // Now ToggleDemoMode succeeds and activates Demo Mode
        let outcome2_str = take_string(pacer_controller_handle_action(handle, toggle_req.as_ptr()));
        let outcome2_val: Value = serde_json::from_str(&outcome2_str).unwrap();
        let outcome2: ControllerOutcome = serde_json::from_value(outcome2_val["ok"].clone()).unwrap();
        assert!(outcome2.snapshot.is_demo_mode);
        assert_eq!(outcome2.refresh, RefreshPlan::All { force: true });

        pacer_controller_free(handle);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn demo_preview_snapshot_returns_ui_snapshot() {
        let req = CString::new(r#"{"includeOnboarding":false,"sandboxed":false}"#).unwrap();
        let resp: Value = serde_json::from_str(&take_string(pacer_demo_preview_snapshot(req.as_ptr()))).unwrap();
        let snap: UiSnapshot = serde_json::from_value(resp["ok"].clone()).unwrap();
        assert!(snap.is_demo_mode);
        assert!(snap.menu.items.iter().any(|item| matches!(item, MenuItemSpec::UsageCard { .. })));
    }
    #[test]
    fn controller_refresh_does_not_block_concurrent_snapshot() {
        use std::sync::mpsc;
        use std::time::Duration;

        struct CallbackGate {
            started_tx: Mutex<Option<mpsc::Sender<()>>>,
            release_rx: Mutex<mpsc::Receiver<()>>,
        }

        unsafe extern "C" fn slow_script_cb(
            user_data: *mut c_void,
            _script_name: *const c_char,
            _args_json: *const c_char,
            _timeout: f64,
        ) -> *mut c_char {
            let gate = unsafe { &*(user_data as *const CallbackGate) };
            if let Some(tx) = gate.started_tx.lock().unwrap().take() {
                let _ = tx.send(());
            }
            let _ = gate.release_rx.lock().unwrap().recv_timeout(Duration::from_secs(5));
            let b64 = BASE64.encode(r#"{"usedPercent":42.0,"windowSeconds":86400}"#);
            let payload = serde_json::json!({ "okBase64": b64 }).to_string();
            CString::new(payload).unwrap().into_raw()
        }

        unsafe extern "C" fn free_script_str(ptr: *mut c_char) {
            if !ptr.is_null() {
                unsafe { drop(CString::from_raw(ptr)) };
            }
        }

        let dir = std::env::temp_dir().join(format!("pacer-ffi-concurrent-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let cfg_path = dir.join("config.json");
        let cfg = serde_json::json!({
            "version": 1,
            "enabled": true,
            "demoMode": false,
            "meters": [{
                "id": "slow-script",
                "name": "Slow",
                "enabled": true,
                "source": { "type": "script", "script": "slow.sh" }
            }]
        });
        fs::write(&cfg_path, serde_json::to_string_pretty(&cfg).unwrap()).unwrap();

        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let gate = Box::new(CallbackGate {
            started_tx: Mutex::new(Some(started_tx)),
            release_rx: Mutex::new(release_rx),
        });
        let gate_ptr = (&*gate as *const CallbackGate) as *mut c_void;

        let init = serde_json::json!({
            "configPath": cfg_path.to_string_lossy(),
            "historyPath": null,
            "scriptsDir": dir.to_string_lossy(),
            "appBinaryPath": "/usr/local/bin/pacer",
            "platform": "macOSSandboxed",
            "loginItemEnabled": false,
            "localOffsetSecs": 0
        })
        .to_string();
        let c_init = CString::new(init).unwrap();
        let handle = pacer_controller_new(
            c_init.as_ptr(),
            Some(slow_script_cb),
            Some(free_script_str),
            gate_ptr,
        );
        assert!(!handle.is_null());

        let handle_addr = handle as usize;
        let refresh_thread = std::thread::spawn(move || {
            let req = CString::new(r#"{"plan":{"kind":"all","force":true}}"#).unwrap();
            take_string(pacer_controller_refresh(
                handle_addr as *mut PacerControllerHandle,
                req.as_ptr(),
            ))
        });

        started_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("refresh should enter slow script callback");

        // Snapshot must succeed immediately without waiting for release_tx!
        let snap_str = take_string(pacer_controller_snapshot(handle, std::ptr::null()));
        let snap_val: Value = serde_json::from_str(&snap_str).unwrap();
        assert!(snap_val.get("ok").is_some(), "snapshot failed during in-flight refresh: {snap_str}");

        let _ = release_tx.send(());
        let refresh_str = refresh_thread.join().unwrap();
        let refresh_val: Value = serde_json::from_str(&refresh_str).unwrap();
        assert!(refresh_val.get("ok").is_some(), "refresh failed: {refresh_str}");

        pacer_controller_free(handle);
        drop(gate);
        let _ = fs::remove_dir_all(&dir);
    }
}
