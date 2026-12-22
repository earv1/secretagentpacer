use pacer_core::presenter::{
    CalloutBadge, ChartGeometry, OnboardingCardModel, SemanticColor, UsageCardModel,
};
use pacer_core::PaceLevel;
use tiny_skia::Color;

use crate::canvas::{Canvas, FontWeight};
use crate::theme::{with_alpha, ThemePalette};

pub fn paint_usage_card(
    canvas: &mut Canvas,
    model: &UsageCardModel,
    origin_y: f32,
    theme: &ThemePalette,
) {
    let m = &model.metrics;
    let content_left = m.horizontal_inset as f32;
    let content_right = (m.card_width - m.horizontal_inset) as f32;
    let content_width = content_right - content_left;
    let header_center_y = origin_y + m.top_padding as f32 + m.header_height as f32 * 0.5;

    let accent = theme.color_for(model.level_color);

    // Status dot (8pt diameter)
    let dot_r = 4.0f32;
    canvas.fill_circle(content_left + dot_r, header_center_y, dot_r, accent);

    // Right-aligned readout ("72% left" or "No data")
    let readout_color = if model.level == PaceLevel::Unknown {
        theme.label_secondary
    } else {
        accent
    };
    let (rem_w, rem_h) = canvas.measure_text(&model.remaining_text, 13.0, FontWeight::SemiBold);
    let rem_x = content_right - rem_w.ceil();
    let rem_y = header_center_y - rem_h * 0.5;
    canvas.draw_text(
        &model.remaining_text,
        rem_x,
        rem_y,
        13.0,
        FontWeight::SemiBold,
        readout_color,
    );

    // Left title + optional detail tag pill
    let title_x = content_left + 8.0 + 6.0;
    let max_left_right_edge = rem_x - 8.0;
    let tag_pad_x = 5.0f32;
    let tag_pad_y = 1.5f32;

    let tag_full_w = model
        .detail
        .as_deref()
        .map(|d| canvas.measure_text(d, 9.5, FontWeight::SemiBold).0.ceil() + tag_pad_x * 2.0)
        .unwrap_or(0.0);
    let reserved_for_tag = if model.detail.is_some() {
        tag_full_w.min(64.0) + 6.0
    } else {
        0.0
    };
    let max_title_w = (max_left_right_edge - title_x - reserved_for_tag).max(40.0);
    let (natural_title_w, title_h) = canvas.measure_text(&model.title, 13.0, FontWeight::SemiBold);
    let title_w = natural_title_w.ceil().min(max_title_w);
    let title_y = header_center_y - title_h * 0.5;
    canvas.draw_text_truncated(
        &model.title,
        title_x,
        title_y,
        max_title_w,
        13.0,
        FontWeight::SemiBold,
        theme.label_primary,
    );

    if let Some(detail) = &model.detail {
        let tag_x = title_x + title_w + 6.0;
        let avail_tag_w = max_left_right_edge - tag_x;
        if avail_tag_w >= 22.0 {
            let (tw, th) = canvas.measure_text(detail, 9.5, FontWeight::SemiBold);
            let pill_w = (tw.ceil() + tag_pad_x * 2.0).min(avail_tag_w);
            let pill_h = th.ceil() + tag_pad_y * 2.0;
            let pill_y = header_center_y - pill_h * 0.5;
            canvas.fill_rounded_rect(tag_x, pill_y, pill_w, pill_h, 4.0, theme.tag_bg);
            canvas.draw_text_truncated(
                detail,
                tag_x + tag_pad_x,
                pill_y + tag_pad_y,
                pill_w - tag_pad_x * 2.0,
                9.5,
                FontWeight::SemiBold,
                theme.label_secondary,
            );
        }
    }

    // Chart box
    let mut y = origin_y + m.top_padding as f32 + m.header_height as f32;
    if let Some(chart) = &model.chart {
        let box_x = m.chart_box_rect.x as f32;
        let box_y = origin_y + m.chart_box_rect.y as f32;
        let box_w = m.chart_box_rect.width as f32;
        let box_h = m.chart_box_rect.height as f32;

        canvas.fill_rounded_rect(box_x, box_y, box_w, box_h, 8.0, theme.chart_box_fill);
        canvas.stroke_rounded_rect(
            box_x + 0.375,
            box_y + 0.375,
            box_w - 0.75,
            box_h - 0.75,
            7.75,
            0.75,
            theme.chart_box_border,
        );

        if chart.has_timeline {
            paint_timeline_chart(canvas, model, chart, origin_y, accent, theme);
        } else {
            paint_fallback_chart(canvas, chart, box_x, box_y, box_w, accent, theme);
        }

        y = box_y + box_h;
    }

    // Footer rows (metadata, secondary windows, note, error)
    let mut has_footer = false;
    if let Some(meta) = &model.metadata_line {
        y += 6.0;
        let lines = canvas.wrap_text(meta, 10.0, FontWeight::Regular, content_width);
        let (_, lh) = canvas.measure_text("Ag", 10.0, FontWeight::Regular);
        for line in lines {
            canvas.draw_text(
                &line,
                content_left,
                y,
                10.0,
                FontWeight::Regular,
                theme.label_secondary,
            );
            y += lh + 1.0;
        }
        has_footer = true;
    }

    if !model.secondary_rows.is_empty() {
        y += 5.0;
        let dot_indent = 11.0f32;
        for (idx, row) in model.secondary_rows.iter().enumerate() {
            if idx > 0 {
                y += 3.0;
            }
            let (_, lh) = canvas.measure_text("Ag", 11.0, FontWeight::SemiBold);
            let dot_color = theme.color_for(row.color);
            canvas.fill_circle(content_left + 3.0, y + lh * 0.5, 3.0, dot_color);

            let mut row_x = content_left + dot_indent;
            let label_prefix = format!("{}: ", row.label);
            let (lw, _) = canvas.measure_text(&label_prefix, 11.0, FontWeight::SemiBold);
            canvas.draw_text(
                &label_prefix,
                row_x,
                y,
                11.0,
                FontWeight::SemiBold,
                theme.label_primary,
            );
            row_x += lw;

            let (rw, _) = canvas.measure_text(&row.remaining_text, 11.0, FontWeight::SemiBold);
            canvas.draw_text(
                &row.remaining_text,
                row_x,
                y,
                11.0,
                FontWeight::SemiBold,
                theme.label_primary,
            );
            row_x += rw;

            if let Some(resets) = &row.resets_text {
                let resets_str = format!(" · {resets}");
                canvas.draw_text_truncated(
                    &resets_str,
                    row_x,
                    y + 0.5,
                    (content_right - row_x).max(20.0),
                    10.5,
                    FontWeight::Regular,
                    theme.label_secondary,
                );
            }
            y += lh;
        }
        has_footer = true;
    }

    if let Some(note) = &model.note {
        y += 4.0;
        let lines = canvas.wrap_text(note, 10.0, FontWeight::Regular, content_width);
        let (_, lh) = canvas.measure_text("Ag", 10.0, FontWeight::Regular);
        for line in lines {
            canvas.draw_text(
                &line,
                content_left,
                y,
                10.0,
                FontWeight::Regular,
                theme.label_secondary,
            );
            y += lh + 1.0;
        }
        has_footer = true;
    }

    if let Some(error) = &model.error {
        y += if !has_footer && model.chart.is_none() {
            5.0
        } else {
            4.0
        };
        let lines = canvas.wrap_text(error, 10.5, FontWeight::Regular, content_width);
        let (_, lh) = canvas.measure_text("Ag", 10.5, FontWeight::Regular);
        for line in lines {
            canvas.draw_text(
                &line,
                content_left,
                y,
                10.5,
                FontWeight::Regular,
                theme.red,
            );
            y += lh + 1.0;
        }
    }
}

fn paint_timeline_chart(
    canvas: &mut Canvas,
    model: &UsageCardModel,
    chart: &ChartGeometry,
    origin_y: f32,
    accent: Color,
    theme: &ThemePalette,
) {
    let m = &model.metrics;
    let plot_min_x = chart.plot_rect.x as f32;
    let plot_max_x = (chart.plot_rect.x + chart.plot_rect.width) as f32;
    let plot_min_y = origin_y + chart.plot_rect.y as f32;
    let plot_max_y = origin_y + (chart.plot_rect.y + chart.plot_rect.height) as f32;

    // 1. Horizontal gridlines & Y-axis labels
    let plot_h = plot_max_y - plot_min_y;
    for (idx, (y_frac, label)) in chart.y_ticks.iter().enumerate() {
        let y = plot_max_y - (*y_frac as f32) * plot_h;
        let line_color = if idx == chart.y_ticks.len().saturating_sub(1) {
            theme.zero_grid_line
        } else {
            theme.grid_line
        };
        canvas.draw_line(plot_min_x, y, plot_max_x, y, 0.5, line_color);
        let (lw, lh) = canvas.measure_text(label, 10.0, FontWeight::Regular);
        canvas.draw_text(
            label,
            plot_min_x - 5.0 - lw.ceil(),
            y - lh * 0.5,
            10.0,
            FontWeight::Regular,
            theme.label_secondary,
        );
    }

    // 1b. Subtle vertical day dividers for multi-day windows
    for &x in &chart.vertical_dividers {
        canvas.draw_line(
            x as f32,
            plot_min_y,
            x as f32,
            plot_max_y,
            0.5,
            theme.day_divider,
        );
    }

    // 2. Soft vertical gradient under measured trajectory
    if !chart.is_depleted || chart.actual_polyline.len() >= 2 {
        if let Some(cur) = chart.current_point {
            let cur_x = cur.x as f32;
            if cur_x > plot_min_x + 0.5 {
                let mut poly: Vec<(f32, f32)> = if chart.actual_polyline.len() >= 2 {
                    chart
                        .actual_polyline
                        .iter()
                        .map(|p| (p.x as f32, origin_y + p.y as f32))
                        .collect()
                } else {
                    vec![
                        (
                            chart.break_even_line.0.x as f32,
                            origin_y + chart.break_even_line.0.y as f32,
                        ),
                        (cur_x, origin_y + cur.y as f32),
                    ]
                };
                let first_x = poly[0].0;
                poly.push((cur_x, plot_max_y));
                poly.push((first_x, plot_max_y));
                let top_alpha = if theme.is_dark() { 0.14 } else { 0.11 };
                canvas.fill_polygon_vertical_gradient(
                    &poly,
                    plot_min_y,
                    plot_max_y,
                    with_alpha(accent, top_alpha),
                    with_alpha(accent, 0.01),
                );
            }
        }
    }

    // 3. Surplus / deficit wedge shading between average burn line and break-even diagonal
    if !chart.is_finished {
        if let (Some((avg_s, avg_e)), Some(surplus)) = (chart.average_line, chart.surplus_percent) {
            if surplus.abs() >= 0.5 && (avg_e.x - avg_s.x).abs() > 1.0 {
                let ts = ((avg_s.x - chart.plot_rect.x) / chart.plot_rect.width).clamp(0.0, 1.0);
                let te = ((avg_e.x - chart.plot_rect.x) / chart.plot_rect.width).clamp(0.0, 1.0);
                let diag_s_y = origin_y + (chart.plot_rect.y + ts * chart.plot_rect.height) as f32;
                let diag_e_y = origin_y + (chart.plot_rect.y + te * chart.plot_rect.height) as f32;
                let sx = avg_s.x as f32;
                let sy = origin_y + avg_s.y as f32;
                let ex = avg_e.x as f32;
                let ey = origin_y + avg_e.y as f32;

                let wedge_color = if model.level == PaceLevel::Unknown {
                    with_alpha(theme.unknown, 0.10)
                } else if surplus >= 0.0 {
                    with_alpha(accent, if theme.is_dark() { 0.12 } else { 0.10 })
                } else {
                    let base = if model.level == PaceLevel::Red {
                        theme.red
                    } else {
                        theme.amber
                    };
                    with_alpha(base, if theme.is_dark() { 0.13 } else { 0.10 })
                };

                let ds = sy - diag_s_y;
                let de = ey - diag_e_y;
                if ds * de < 0.0 {
                    let u = ds / (ds - de);
                    let ix = sx + u * (ex - sx);
                    let iy = sy + u * (ey - sy);
                    let tri1 = [(sx, sy), (ix, iy), (sx, diag_s_y)];
                    let tri2 = [(ix, iy), (ex, ey), (ex, diag_e_y)];
                    canvas.fill_polygon(&tri1, wedge_color);
                    canvas.fill_polygon(&tri2, wedge_color);
                } else {
                    let quad = [(sx, sy), (ex, ey), (ex, diag_e_y), (sx, diag_s_y)];
                    canvas.fill_polygon(&quad, wedge_color);
                }
            }
        }
    }

    // 4. Break-even diagonal (dashed)
    canvas.draw_dashed_line(
        chart.break_even_line.0.x as f32,
        origin_y + chart.break_even_line.0.y as f32,
        chart.break_even_line.1.x as f32,
        origin_y + chart.break_even_line.1.y as f32,
        1.0,
        [m.break_even_dash[0] as f32, m.break_even_dash[1] as f32],
        theme.diagonal_line,
    );

    // 5. Faint vertical "now" hairline
    if !chart.is_finished {
        if let Some(cur) = chart.current_point {
            let cy = origin_y + cur.y as f32;
            if cy < plot_max_y - 2.0 {
                let hairline = if theme.is_dark() {
                    with_alpha(theme.label_primary, 0.20)
                } else {
                    with_alpha(theme.label_primary, 0.15)
                };
                canvas.draw_dashed_line(
                    cur.x as f32,
                    cy,
                    cur.x as f32,
                    plot_max_y,
                    0.75,
                    [2.0, 2.0],
                    hairline,
                );
            }
        }
    }

    // 6. Average burn-down trend line
    if let Some((avg_s, avg_e)) = chart.average_line {
        let sx = avg_s.x as f32;
        let sy = origin_y + avg_s.y as f32;
        let ex = avg_e.x as f32;
        let ey = origin_y + avg_e.y as f32;
        if (ex - sx).hypot(ey - sy) > 0.5 {
            if chart.actual_polyline.len() >= 2 {
                canvas.draw_dashed_line(
                    sx,
                    sy,
                    ex,
                    ey,
                    1.6,
                    [6.0, 4.0],
                    with_alpha(accent, if theme.is_dark() { 0.62 } else { 0.55 }),
                );
            } else {
                canvas.draw_line(sx, sy, ex, ey, 2.2, accent);
            }
        }
    }

    // 7. Dashed projection line
    if let Some((ps, pe)) = chart.projection_line {
        canvas.draw_dashed_line(
            ps.x as f32,
            origin_y + ps.y as f32,
            pe.x as f32,
            origin_y + pe.y as f32,
            1.8,
            [m.projection_dash[0] as f32, m.projection_dash[1] as f32],
            with_alpha(accent, 0.88),
        );
    }

    // 8. Solid actual usage polyline
    if chart.actual_polyline.len() >= 2 {
        let pts: Vec<(f32, f32)> = chart
            .actual_polyline
            .iter()
            .map(|p| (p.x as f32, origin_y + p.y as f32))
            .collect();
        canvas.draw_polyline(&pts, m.line_width as f32, accent);
    }

    // 9. Thinned dots (7.7pt outer / 1.1pt white border / 5.5pt colored core)
    let outer_r = (m.dot_outer_diameter * 0.5) as f32;
    let core_r = (m.dot_core_diameter * 0.5) as f32;
    for dot in &chart.thinned_dots {
        if let Some(cur) = chart.current_point {
            if (dot.x - cur.x).hypot(dot.y - cur.y) <= 0.5 {
                continue;
            }
        }
        let dx = dot.x as f32;
        let dy = origin_y + dot.y as f32;
        canvas.fill_circle(dx, dy, outer_r, theme.dot_border);
        canvas.fill_circle(dx, dy, core_r, accent);
    }
    if let Some(cur) = chart.current_point {
        let cx = cur.x as f32;
        let cy = origin_y + cur.y as f32;
        canvas.fill_circle(cx, cy, outer_r, theme.dot_border);
        canvas.fill_circle(cx, cy, core_r, accent);
    }

    // 10. Pre-positioned CalloutBadges (projection_badge & pace_badge)
    if let Some(badge) = &chart.projection_badge {
        let tinted = !badge.text.starts_with('~');
        paint_callout_badge(canvas, badge, origin_y, 4.0, 1.0, tinted, theme);
    }
    if let Some(badge) = &chart.pace_badge {
        paint_callout_badge(canvas, badge, origin_y, 5.0, 1.5, true, theme);
    }

    // 11. X-axis labels below 0% line
    let x_label_y = plot_max_y + 5.0;
    let (start_w, _) = canvas.measure_text(&chart.x_start_label, 10.0, FontWeight::Regular);
    canvas.draw_text(
        &chart.x_start_label,
        plot_min_x,
        x_label_y,
        10.0,
        FontWeight::Regular,
        theme.label_secondary,
    );

    let max_right_w = (plot_max_x - plot_min_x) - start_w.ceil() - 8.0;
    let (end_w, _) = canvas.measure_text(&chart.x_end_label, 10.0, FontWeight::Regular);
    let draw_end_w = end_w.ceil().min(max_right_w.max(20.0));
    let end_x = plot_max_x - draw_end_w;
    canvas.draw_text_truncated(
        &chart.x_end_label,
        end_x,
        x_label_y,
        draw_end_w,
        10.0,
        FontWeight::Regular,
        theme.label_secondary,
    );

    if let Some(interval_label) = &chart.sample_interval_label {
        let (iw, _) = canvas.measure_text(interval_label, 10.0, FontWeight::Regular);
        let ix = (plot_min_x + plot_max_x) * 0.5 - iw * 0.5;
        if ix > plot_min_x + start_w + 12.0 && (ix + iw) < end_x - 12.0 {
            canvas.draw_text(
                interval_label,
                ix,
                x_label_y,
                10.0,
                FontWeight::Regular,
                theme.label_tertiary,
            );
        }
    }
}

fn paint_callout_badge(
    canvas: &mut Canvas,
    badge: &CalloutBadge,
    origin_y: f32,
    pad_x: f32,
    pad_y: f32,
    tinted: bool,
    theme: &ThemePalette,
) {
    let rx = badge.rect.x as f32;
    let ry = origin_y + badge.rect.y as f32;
    let rw = badge.rect.width as f32;
    let rh = badge.rect.height as f32;
    let tint = theme.color_for(badge.color);
    let text_color = if badge.color == SemanticColor::Unknown {
        theme.label_secondary
    } else {
        tint
    };

    canvas.fill_rounded_rect(rx, ry, rw, rh, 4.0, theme.pill_surface);
    if tinted {
        canvas.fill_rounded_rect(
            rx,
            ry,
            rw,
            rh,
            4.0,
            with_alpha(tint, if theme.is_dark() { 0.17 } else { 0.12 }),
        );
        canvas.stroke_rounded_rect(
            rx,
            ry,
            rw,
            rh,
            4.0,
            0.5,
            with_alpha(tint, if theme.is_dark() { 0.32 } else { 0.25 }),
        );
    }

    let (tw, _) = canvas.measure_text(&badge.text, 10.0, FontWeight::SemiBold);
    let max_text_w = (rw - pad_x * 2.0).max(8.0);
    let text_x = rx + ((rw - tw.min(max_text_w)) * 0.5).max(pad_x);
    canvas.draw_text_truncated(
        &badge.text,
        text_x,
        ry + pad_y,
        max_text_w,
        10.0,
        FontWeight::SemiBold,
        text_color,
    );
}

fn paint_fallback_chart(
    canvas: &mut Canvas,
    chart: &ChartGeometry,
    box_x: f32,
    box_y: f32,
    box_w: f32,
    accent: Color,
    theme: &ThemePalette,
) {
    let inset_x = 12.0f32;
    let track_x = box_x + inset_x;
    let track_y = box_y + 11.0;
    let track_w = box_w - inset_x * 2.0;
    let track_h = 8.0f32;

    canvas.fill_rounded_rect(
        track_x,
        track_y,
        track_w,
        track_h,
        4.0,
        with_alpha(theme.label_primary, 0.10),
    );

    let rem_frac = (chart.remaining_percent / 100.0).clamp(0.0, 1.0) as f32;
    if rem_frac > 0.001 {
        let fill_w = (track_w * rem_frac).max(6.0).min(track_w);
        canvas.fill_rounded_rect(track_x, track_y, fill_w, track_h, 4.0, accent);
    }

    if let Some(caption) = &chart.fallback_caption {
        canvas.draw_text_truncated(
            caption,
            track_x,
            track_y + track_h + 7.0,
            track_w,
            10.0,
            FontWeight::Regular,
            theme.label_secondary,
        );
    }
}

pub fn onboarding_card_height(canvas: &Canvas, model: &OnboardingCardModel) -> f32 {
    let card_inset = 8.0f32;
    let pad = 14.0f32;
    let badge_size = 18.0f32;
    let text_x = card_inset + pad;
    let content_width = model.card_width as f32 - 2.0 * text_x;
    let step_text_x = text_x + badge_size + 8.0;
    let step_width = model.card_width as f32 - card_inset - pad - step_text_x;

    let mut y = card_inset + pad;
    let (_, title_lh) = canvas.measure_text("Ag", 14.0, FontWeight::SemiBold);
    let title_lines = canvas.wrap_text(&model.title, 14.0, FontWeight::SemiBold, content_width);
    y += (title_lines.len().max(1) as f32) * title_lh + 3.0;

    let (_, sub_lh) = canvas.measure_text("Ag", 12.0, FontWeight::Regular);
    let sub_lines = canvas.wrap_text(&model.subtitle, 12.0, FontWeight::Regular, content_width);
    y += (sub_lines.len().max(1) as f32) * sub_lh + 10.0;

    let (_, step_lh) = canvas.measure_text("Ag", 12.0, FontWeight::Regular);
    for step in &model.steps {
        let lines = canvas.wrap_text(step, 12.0, FontWeight::Regular, step_width);
        let h = badge_size.max((lines.len().max(1) as f32) * step_lh);
        y += h + 7.0;
    }

    (y - 7.0 + pad + card_inset).ceil()
}

pub fn paint_onboarding_card(
    canvas: &mut Canvas,
    model: &OnboardingCardModel,
    origin_y: f32,
    theme: &ThemePalette,
) -> f32 {
    let card_inset = 8.0f32;
    let pad = 14.0f32;
    let badge_size = 18.0f32;
    let width = model.card_width as f32;
    let text_x = card_inset + pad;
    let content_width = width - 2.0 * text_x;
    let step_text_x = text_x + badge_size + 8.0;
    let step_width = width - card_inset - pad - step_text_x;
    let total_height = onboarding_card_height(canvas, model);

    // Accent-tinted rounded card
    let card_x = card_inset;
    let card_y = origin_y + card_inset;
    let card_w = width - 2.0 * card_inset;
    let card_h = total_height - 2.0 * card_inset;
    canvas.fill_rounded_rect(
        card_x,
        card_y,
        card_w,
        card_h,
        10.0,
        with_alpha(theme.accent, if theme.is_dark() { 0.16 } else { 0.10 }),
    );
    canvas.stroke_rounded_rect(
        card_x,
        card_y,
        card_w,
        card_h,
        10.0,
        1.5,
        with_alpha(theme.accent, 0.65),
    );

    let mut y = origin_y + card_inset + pad;
    let (_, title_lh) = canvas.measure_text("Ag", 14.0, FontWeight::SemiBold);
    for line in canvas.wrap_text(&model.title, 14.0, FontWeight::SemiBold, content_width) {
        canvas.draw_text(
            &line,
            text_x,
            y,
            14.0,
            FontWeight::SemiBold,
            theme.label_primary,
        );
        y += title_lh;
    }
    y += 3.0;

    let (_, sub_lh) = canvas.measure_text("Ag", 12.0, FontWeight::Regular);
    for line in canvas.wrap_text(&model.subtitle, 12.0, FontWeight::Regular, content_width) {
        canvas.draw_text(
            &line,
            text_x,
            y,
            12.0,
            FontWeight::Regular,
            theme.label_secondary,
        );
        y += sub_lh;
    }
    y += 10.0;

    let (_, step_lh) = canvas.measure_text("Ag", 12.0, FontWeight::Regular);
    let white = Color::from_rgba8(255, 255, 255, 255);
    for (idx, step) in model.steps.iter().enumerate() {
        let lines = canvas.wrap_text(step, 12.0, FontWeight::Regular, step_width);
        let text_h = (lines.len().max(1) as f32) * step_lh;
        let row_h = badge_size.max(text_h);

        let badge_cx = text_x + badge_size * 0.5;
        let badge_cy = y + badge_size * 0.5;
        canvas.fill_circle(badge_cx, badge_cy, badge_size * 0.5, theme.accent);

        let num_str = format!("{}", idx + 1);
        let (nw, nh) = canvas.measure_text(&num_str, 11.0, FontWeight::Bold);
        canvas.draw_text(
            &num_str,
            badge_cx - nw * 0.5,
            badge_cy - nh * 0.5,
            11.0,
            FontWeight::Bold,
            white,
        );

        let mut ty = y + ((row_h - text_h) * 0.5).max(0.0);
        for line in lines {
            canvas.draw_text(
                &line,
                step_text_x,
                ty,
                12.0,
                FontWeight::Regular,
                theme.label_primary,
            );
            ty += step_lh;
        }

        y += row_h + 7.0;
    }

    total_height
}
