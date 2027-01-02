use super::*;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    RotoBrush,
    FreezeMatte,
    PropagateMatte,
    Cube,
    Null,
    Ruler,
    Guides,
    Graph,
    Dimensions,
    Modes,
    Rotate,
    Scale,
    ScaleLink,
    ScaleUnlink,
    FirstFrame,
    PreviousFrame,
    NextFrame,
    LastFrame,
    MarkIn,
    MarkOut,
    MotionBlur,
    Solo,
    Pen,
    Points,
    Tangent,
    MotionPath,
    Safe,
    LayerBounds,
    Thirds,
    FourViews,
    Controls3d,
    WireSphere,
    Transparency,
    Text,
    Select,
    Hand,
    Zoom,
    Rectangle,
    Region,
    Ellipse,
    Orbit,
    InspectionLight,
    DirectionalLight,
    PointLight,
    SpotLight,
    AreaLight,
    AmbientLight,
    Fit,
    Queue,
    Workspace,
    Save,
    Play,
    Pause,
    Collapse,
    Expand,
    Audio,
    Image,
    Video,
    Camera,
    Vector,
    Composition,
    Solid,
    Folder,
    Organize,
    Settings,
    Eye,
    EyeOff,
    Crosshair,
    DisclosureRight,
    DisclosureDown,
    KeyPrevious,
    KeyNext,
    Keyframe,
    KeyframePartial,
    KeyframeSet,
}
pub(super) fn project_item_color(icon: Icon) -> Color32 {
    let (r, g, b) = match icon {
        Icon::Folder => (226, 193, 130),
        Icon::Composition => (185, 161, 240),
        Icon::Image => (146, 206, 157),
        Icon::Video => (137, 195, 237),
        Icon::Camera | Icon::DirectionalLight | Icon::PointLight | Icon::SpotLight | Icon::AreaLight | Icon::AmbientLight => (242, 203, 139),
        Icon::Audio => (111, 211, 202),
        Icon::Text => (229, 174, 208),
        Icon::Vector | Icon::Ellipse => (236, 173, 135),
        Icon::Cube => (173, 190, 240),
        _ => (174, 185, 199),
    };
    Color32::from_rgb(r, g, b)
}
pub fn paint(ui: &egui::Ui, rect: Rect, icon: Icon, color: Color32) {
    let center = rect.center();
    // Keep the toolbar visually light and compact.  The icon buttons are used
    // in several panels, so applying the scale at the primitive helper keeps
    // all of them consistent instead of requiring per-toolbar tuning.
    let icon_scale = 0.85_f32;
    let p = ui.painter();
    let s = egui::Stroke::new(1.4, color);
    let point = |x: f32, y: f32| center + egui::vec2(x * icon_scale, y * icon_scale);
    let line = |a: (f32, f32), b: (f32, f32)| {
        p.line_segment([point(a.0, a.1), point(b.0, b.1)], s);
    };
    match icon {
        Icon::InspectionLight => {
            p.circle_stroke(center,3.8,s);
            for i in 0..8 {
                let a=(i as f32)*std::f32::consts::FRAC_PI_4;
                let (sin,cos)=a.sin_cos();
                line((cos*6.,sin*6.),(cos*9.,sin*9.));
            }
        }
        Icon::DirectionalLight => {
            // The native viewer's diamond emitter + directional arrow.
            p.add(egui::Shape::closed_line(vec![point(-4.,-5.),point(1.,0.),point(-4.,5.),point(-9.,0.)],s));
            line((2.,0.),(9.,0.));line((5.,-3.),(9.,0.));line((5.,3.),(9.,0.));
        }
        Icon::PointLight => {
            p.circle_stroke(center,2.5*icon_scale,s);
            for i in 0..8 {let a=i as f32*std::f32::consts::FRAC_PI_4;let (sin,cos)=a.sin_cos();
                line((cos*4.5,sin*4.5),(cos*8.,sin*8.));}
        }
        Icon::SpotLight => {
            // A source and an expanding finite cone, like the viewer marker.
            p.circle_stroke(point(0.,-6.),1.5*icon_scale,s);
            line((0.,-4.5),(-7.,6.));line((0.,-4.5),(7.,6.));
            p.add(egui::Shape::line(vec![point(-7.,6.),point(-3.,8.),point(3.,8.),point(7.,6.)],s));
        }
        Icon::AreaLight => {
            p.rect_stroke(Rect::from_two_pos(point(-7.,-6.),point(7.,1.)),0.,s,egui::StrokeKind::Inside);
            for x in [-4.,0.,4.] {line((x,3.),(x,8.));}
        }
        Icon::AmbientLight => {
            p.circle_stroke(center,6.5*icon_scale,s);
            p.circle_stroke(center,3.*icon_scale,s);
        }
        Icon::Crosshair => {
            p.circle_stroke(center, 4.0, s);
            for (a, b) in [
                ((-9., 0.), (-3., 0.)),
                ((3., 0.), (9., 0.)),
                ((0., -9.), (0., -3.)),
                ((0., 3.), (0., 9.)),
            ] {
                line(a, b);
            }
        }
        Icon::DisclosureRight => {
            line((-2., -5.), (3., 0.));
            line((3., 0.), (-2., 5.));
        }
        Icon::DisclosureDown => {
            line((-5., -2.), (0., 3.));
            line((0., 3.), (5., -2.));
        }
        Icon::KeyPrevious | Icon::KeyNext => {
            let direction = if matches!(icon, Icon::KeyPrevious) {
                -1.
            } else {
                1.
            };
            line((-direction * 2.5, -5.), (direction * 2.5, 0.));
            line((direction * 2.5, 0.), (-direction * 2.5, 5.));
        }
        Icon::Keyframe | Icon::KeyframePartial | Icon::KeyframeSet => {
            let points = [(0., -6.), (6., 0.), (0., 6.), (-6., 0.)].map(|(x, y)| point(x, y));
            if matches!(icon, Icon::KeyframeSet) {
                p.add(egui::Shape::convex_polygon(
                    points.to_vec(),
                    color,
                    egui::Stroke::NONE,
                ));
            } else {
                p.add(egui::Shape::closed_line(points.to_vec(), s));
                if matches!(icon, Icon::KeyframePartial) {
                    p.circle_filled(center, 1.8, color);
                }
            }
        }
        Icon::Cube => {
            for (a, b) in [
                ((-7., -4.), (0., -8.)),
                ((0., -8.), (7., -4.)),
                ((7., -4.), (0., 0.)),
                ((0., 0.), (-7., -4.)),
                ((-7., -4.), (-7., 4.)),
                ((-7., 4.), (0., 8.)),
                ((0., 8.), (7., 4.)),
                ((7., 4.), (7., -4.)),
                ((0., 0.), (0., 8.)),
            ] {
                line(a, b);
            }
        }
        Icon::FreezeMatte => {
            let p = ui.painter();
            let c = rect.center();
            let stroke = egui::Stroke::new(1.2, color);
            for angle in [0.0_f32, std::f32::consts::FRAC_PI_3, std::f32::consts::PI * 2. / 3.] {
                let d = egui::vec2(angle.cos(), angle.sin());
                p.line_segment([c - d * 7., c + d * 7.], stroke);
                for sign in [-1., 1.] {
                    let end = c + d * (7. * sign);
                    let cross = egui::vec2(-d.y, d.x);
                    p.line_segment([end, end - d * (2.7 * sign) + cross * 2.1], stroke);
                    p.line_segment([end, end - d * (2.7 * sign) - cross * 2.1], stroke);
                }
            }
        }
        Icon::PropagateMatte => {
            let p = ui.painter();
            let c = rect.center();
            let stroke = egui::Stroke::new(1.3, color);
            for offset in [-5., 0., 5.] {
                let x = c.x + offset;
                p.line_segment([egui::pos2(x - 2., c.y - 4.), egui::pos2(x + 1.5, c.y)], stroke);
                p.line_segment([egui::pos2(x + 1.5, c.y), egui::pos2(x - 2., c.y + 4.)], stroke);
            }
        }
        Icon::RotoBrush => {
            p.circle_stroke(point(-3., 3.), 4., s);
            line((-1., 1.), (6., -6.));
            line((2., 1.), (8., -5.));
            line((6., -6.), (8., -5.));
        }
        Icon::Null => {
            p.rect_stroke(
                Rect::from_center_size(center, Vec2::splat(10.)),
                0.,
                s,
                egui::StrokeKind::Inside,
            );
            line((-8., 0.), (8., 0.));
            line((0., -8.), (0., 8.));
        }
        Icon::Ruler => {
            line((-7., -5.), (7., -5.));
            line((-7., -5.), (-7., 7.));
            for x in [-3., 1., 5.] {
                line((x, -5.), (x, -1.));
            }
            for y in [-1., 3., 7.] {
                line((-7., y), (-3., y));
            }
        }
        Icon::Guides => {
            line((-3., -7.), (-3., 7.));
            line((-7., 2.), (7., 2.));
        }
        Icon::Graph => {
            line((-7., -7.), (-7., 7.));
            line((-7., 7.), (8., 7.));
            p.add(egui::Shape::line(
                vec![
                    point(-5., 5.),
                    point(-1., 4.),
                    point(2., -3.),
                    point(7., -6.),
                ],
                s,
            ));
        }
        Icon::Dimensions => {
            line((-7., 0.), (7., 0.));
            line((-4., -3.), (-7., 0.));
            line((-4., 3.), (-7., 0.));
            line((4., -3.), (7., 0.));
            line((4., 3.), (7., 0.));
            p.circle_stroke(center, 3., s);
        }
        Icon::Modes => {
            for y in [-5., 0., 5.] {
                line((-7., y), (7., y));
            }
            for (x, y) in [(-3., -5.), (3., 0.), (-1., 5.)] {
                p.circle_filled(point(x, y), 2., color);
            }
        }
        Icon::ScaleLink | Icon::ScaleUnlink => {
            for x in [-4., 4.] {
                p.rect_stroke(
                    Rect::from_center_size(point(x, 0.), egui::vec2(7., 5.)),
                    2.5,
                    s,
                    egui::StrokeKind::Inside,
                );
            }
            if matches!(icon, Icon::ScaleLink) {
                line((-3., 0.), (3., 0.));
            } else {
                line((-1., 6.), (2., 3.));
                line((-2., -3.), (1., -6.));
            }
        }
        Icon::Scale => {
            p.rect_stroke(
                Rect::from_min_max(point(-7., 1.), point(-1., 7.)),
                0.,
                s,
                egui::StrokeKind::Inside,
            );
            p.arrow(point(-1., 1.), egui::vec2(8., -8.), s);
        }
        Icon::Rotate => {
            let points = (0..=20)
                .map(|i| {
                    let a = i as f32 / 20. * 5.2;
                    point(a.cos() * 7., a.sin() * 7.)
                })
                .collect();
            p.add(egui::Shape::line(points, s));
            line((7., 0.), (3., -1.));
            line((7., 0.), (6., 4.));
        }
        Icon::FirstFrame | Icon::PreviousFrame | Icon::NextFrame | Icon::LastFrame => {
            let right = matches!(icon, Icon::NextFrame | Icon::LastFrame);
            let sign = if right { 1. } else { -1. };
            p.add(egui::Shape::convex_polygon(
                vec![
                    point(-sign * 4., -6.),
                    point(sign * 4., 0.),
                    point(-sign * 4., 6.),
                ],
                color,
                egui::Stroke::NONE,
            ));
            if matches!(icon, Icon::FirstFrame | Icon::LastFrame) {
                line((sign * 7., -6.), (sign * 7., 6.));
            } else {
                line((-sign * 7., -6.), (-sign * 7., 6.));
            }
        }

        Icon::MarkIn | Icon::MarkOut => {
            let side = if matches!(icon, Icon::MarkIn) {
                -1.
            } else {
                1.
            };
            let edge = side * 5.;
            let tip = -side * 3.;
            line((edge, -7.), (edge, 7.));
            line((edge, -7.), (edge - side * 3., -7.));
            line((edge, 7.), (edge - side * 3., 7.));
            line((edge + -side * 2., 0.), (tip, 0.));
            line((tip, 0.), (tip + side * 3., -3.));
            line((tip, 0.), (tip + side * 3., 3.));
        }
        Icon::Solo => {
            p.circle_filled(point(0., 0.), 3.5, color);
        }
        Icon::MotionBlur => {
            for (x, a) in [(-5., 0.3), (0., 0.6), (5., 1.)] {
                p.circle_stroke(
                    point(x, 0.),
                    4.,
                    egui::Stroke::new(1.5, color.gamma_multiply(a)),
                );
            }
        }
        Icon::Points => {
            p.add(egui::Shape::closed_line(
                vec![
                    point(-5., -8.),
                    point(-4., 7.),
                    point(0., 2.),
                    point(6., 2.),
                ],
                s,
            ));
        }
        Icon::MotionPath => {
            // Curved trajectory with three actual key anchors. Unlike Pen
            // and tangent mode, this is a display toggle, not a drawing tool.
            let anchors=[point(-7.,5.),point(0.,-3.),point(7.,2.)];
            for curve in [
                [anchors[0],point(-6.,-2.),point(-3.,-5.),anchors[1]],
                [anchors[1],point(3.,-2.),point(3.,5.),anchors[2]],
            ] {
                p.add(egui::epaint::CubicBezierShape::from_points_stroke(curve,false,Color32::TRANSPARENT,s));
            }
            for anchor in anchors{p.circle_filled(anchor,1.65,color);}
        }
        Icon::Tangent => {
            line((-7., 5.), (0., -5.));
            line((0., -5.), (7., 5.));
            p.circle_filled(point(0., -5.), 2., color);
        }
        Icon::Pen => {
            p.add(egui::Shape::closed_line(
                vec![point(0., -8.), point(6., 3.), point(0., 7.), point(-6., 3.)],
                s,
            ));
            line((0., -7.), (0., 3.));
            p.circle_stroke(point(0., 3.), 2., s);
        }
        Icon::LayerBounds => {
            let corners = [(-8., -6.), (8., -6.), (8., 6.), (-8., 6.)];
            p.add(egui::Shape::closed_line(
                corners.map(|(x, y)| point(x, y)).to_vec(),
                s,
            ));
            p.circle_filled(center, 1.3, color);
        }
        Icon::Safe => {
            for size in [16., 10.] {
                p.rect_stroke(
                    Rect::from_center_size(center, Vec2::splat(size)),
                    0.,
                    s,
                    egui::StrokeKind::Inside,
                );
            }
        }
        Icon::Transparency => {
            let side=rect.width().min(rect.height())*0.32;
            let min=rect.center()-egui::vec2(side,side);
            for y in 0..2 {for x in 0..2{
                let cell=Rect::from_min_size(min+egui::vec2(x as f32*side,y as f32*side),Vec2::splat(side));
                if (x+y)%2==0 {p.rect_filled(cell,0.,color);}
                else {p.rect_stroke(cell,0.,egui::Stroke::new(1.,color),egui::StrokeKind::Inside);}
            }}
        }
        Icon::Controls3d => {
            // Orthogonal axis arrows: visually distinct from wire sphere and
            // quadrant layout. Same compact icon button and active tint.
            line((0.,5.),(0.,-8.));line((-2.5,-5.),(0.,-8.));line((2.5,-5.),(0.,-8.));
            line((0.,5.),(8.,1.));line((4.5,0.5),(8.,1.));line((6.5,4.5),(8.,1.));
            line((0.,5.),(-8.,1.));line((-4.5,0.5),(-8.,1.));line((-6.5,4.5),(-8.,1.));
        }
        Icon::FourViews => {
            p.rect_stroke(Rect::from_min_max(point(-8.,-8.),point(8.,8.)),0.,s,egui::StrokeKind::Inside);
            line((0.,-8.),(0.,8.));line((-8.,0.),(8.,0.));
        }
        Icon::WireSphere => {
            p.circle_stroke(center,6.8,s);
            for (rx,ry) in [(3.3,8.),(8.,3.3)]{
                let points=(0..=24).map(|i|{let a=i as f32*std::f32::consts::TAU/24.;point(rx*a.cos(),ry*a.sin())}).collect::<Vec<_>>();
                p.add(egui::Shape::line(points,s));
            }
            line((-8.,0.),(8.,0.));
        }
        Icon::Thirds => {
            for v in [-3., 3.] {
                line((v, -8.), (v, 8.));
                line((-8., v), (8., v));
            }
        }
        Icon::Text => {
            line((-6., -7.), (6., -7.));
            line((0., -7.), (0., 7.));
            line((-3., 7.), (3., 7.));
        }
        Icon::Eye | Icon::EyeOff => {
            p.add(egui::Shape::closed_line(
                vec![
                    point(-8., 0.),
                    point(-4., -4.),
                    point(0., -5.),
                    point(4., -4.),
                    point(8., 0.),
                    point(4., 4.),
                    point(0., 5.),
                    point(-4., 4.),
                ],
                s,
            ));
            p.circle_stroke(center, 2.2, s);
            if matches!(icon, Icon::EyeOff) {
                line((-8., -7.), (8., 7.));
            }
        }
        Icon::Audio => {
            line((-3., -5.), (-3., 4.));
            line((-3., -5.), (5., -7.));
            line((5., -7.), (5., 2.));
            p.circle_filled(point(-5., 5.), 2.5, color);
            p.circle_filled(point(3., 3.), 2.5, color);
        }
        Icon::Image => {
            p.rect_stroke(
                Rect::from_center_size(center, egui::vec2(15., 12.)),
                1.,
                s,
                egui::StrokeKind::Inside,
            );
            line((-6., 4.), (-1., -1.));
            line((-1., -1.), (2., 2.));
            line((2., 2.), (5., -1.));
            p.circle_filled(point(-3., -3.), 1.3, color);
        }
        Icon::Camera => {
            p.rect_stroke(
                Rect::from_min_max(point(-8., -5.), point(3., 5.)),
                1.5,
                s,
                egui::StrokeKind::Inside,
            );
            p.add(egui::Shape::closed_line(
                vec![point(3., -2.), point(8., -5.), point(8., 5.), point(3., 2.)],
                s,
            ));
        }
        Icon::Video => {
            p.rect_stroke(
                Rect::from_center_size(center, egui::vec2(15., 13.)),
                1.,
                s,
                egui::StrokeKind::Inside,
            );
            for x in [-5., 5.] {
                for y in [-4., 0., 4.] {
                    p.circle_filled(point(x, y), 1., color);
                }
            }
        }
        Icon::Vector => {
            p.add(egui::Shape::closed_line(
                vec![point(0., -7.), point(6., 0.), point(0., 7.), point(-6., 0.)],
                s,
            ));
            for (x, y) in [(0., -7.), (6., 0.), (0., 7.), (-6., 0.)] {
                p.rect_filled(
                    Rect::from_center_size(point(x, y), Vec2::splat(3.)),
                    0.,
                    color,
                );
            }
        }
        Icon::Composition => {
            p.rect_stroke(
                Rect::from_center_size(center, egui::vec2(16., 13.)),
                1.,
                s,
                egui::StrokeKind::Inside,
            );
            line((-7., -3.), (7., -3.));
            p.rect_filled(
                Rect::from_min_max(point(-4.5, 0.), point(0., 4.)),
                0.5,
                color.gamma_multiply(0.8),
            );
            p.circle_filled(point(3.5, 2.), 1.7, color);
        }
        Icon::Solid => {
            let bounds = Rect::from_center_size(center, Vec2::splat(12.));
            p.rect_filled(bounds, 1., color.gamma_multiply(0.45));
            p.rect_stroke(bounds, 1., s, egui::StrokeKind::Inside);
        }
        Icon::Folder => {
            p.add(egui::Shape::closed_line(
                vec![
                    point(-7., -5.),
                    point(-2., -5.),
                    point(0., -3.),
                    point(7., -3.),
                    point(7., 6.),
                    point(-7., 6.),
                ],
                s,
            ));
        }
        Icon::Organize => {
            // Three aligned bins and a short sorting arrow.
            for y in [-5., 0., 5.] {
                line((-2.,y),(7.,y));
                p.circle_filled(point(-5.,y),1.1,color);
            }
            line((-8.,-3.),(-8.,4.));
            line((-10.,2.),(-8.,4.));
            line((-6.,2.),(-8.,4.));
        }
        Icon::Settings => {
            p.circle_stroke(center, 5., s);
            p.circle_stroke(center, 1.5, s);
            for (x, y) in [(0., -1.), (1., 0.), (0., 1.), (-1., 0.)] {
                line((x * 5., y * 5.), (x * 8., y * 8.));
            }
        }
        Icon::Play => {
            p.add(egui::Shape::convex_polygon(
                vec![point(-4., -6.), point(6., 0.), point(-4., 6.)],
                color,
                egui::Stroke::NONE,
            ));
        }
        Icon::Pause => {
            line((-3., -6.), (-3., 6.));
            line((3., -6.), (3., 6.));
        }
        Icon::Collapse => {
            line((-2., -5.), (3., 0.));
            line((3., 0.), (-2., 5.));
        }
        Icon::Expand => {
            line((-5., -3.), (0., 2.));
            line((0., 2.), (5., -3.));
        }
        Icon::Select => {
            p.add(egui::Shape::closed_line(
                vec![
                    point(-5., -7.),
                    point(-5., 6.),
                    point(-1., 2.),
                    point(3., 7.),
                    point(5., 6.),
                    point(1., 1.),
                    point(7., 1.),
                ],
                s,
            ));
        }
        Icon::Hand => {
            p.add(egui::Shape::line(
                vec![
                    point(-6., 0.),
                    point(-6., -4.),
                    point(-3., -4.),
                    point(-3., -7.),
                    point(0., -7.),
                    point(0., -5.),
                    point(3., -5.),
                    point(3., -3.),
                    point(6., -3.),
                    point(6., 3.),
                    point(3., 7.),
                    point(-3., 7.),
                    point(-8., 1.),
                    point(-6., 0.),
                ],
                s,
            ));
        }
        Icon::Zoom => {
            p.circle_stroke(point(-2., -2.), 5., s);
            line((2., 2.), (7., 7.));
            line((-5., -2.), (1., -2.));
            line((-2., -5.), (-2., 1.));
        }
        Icon::Rectangle => {
            p.rect_stroke(
                Rect::from_center_size(center, egui::vec2(14., 11.)),
                1.,
                s,
                egui::StrokeKind::Inside,
            );
        }
        Icon::Region => {
            let r=Rect::from_center_size(center,egui::vec2(14.,11.));
            p.rect_stroke(r,0.,s,egui::StrokeKind::Inside);
            for q in [r.left_top(),r.right_top(),r.left_bottom(),r.right_bottom()]{p.rect_filled(Rect::from_center_size(q,egui::vec2(3.,3.)),0.,color);}
        }
        Icon::Ellipse => {
            p.add(egui::Shape::ellipse_stroke(center, egui::vec2(7., 5.5), s));
        }
        Icon::Orbit => {
            p.add(egui::Shape::closed_line(
                vec![
                    point(0., -7.),
                    point(6., -3.),
                    point(6., 4.),
                    point(0., 8.),
                    point(-6., 4.),
                    point(-6., -3.),
                ],
                s,
            ));
            line((-6., -3.), (0., 1.));
            line((0., 1.), (6., -3.));
            line((0., 1.), (0., 8.));
        }
        Icon::Fit => {
            for (x, y) in [(-1., -1.), (-1., 1.), (1., -1.), (1., 1.)] {
                line((x * 7., y * 3.), (x * 7., y * 7.));
                line((x * 7., y * 7.), (x * 3., y * 7.));
            }
        }
        Icon::Queue => {
            for y in [-5., 0., 5.] {
                line((-3., y), (7., y));
                p.circle_filled(point(-7., y), 1.2, color);
            }
        }
        Icon::Workspace => {
            p.rect_stroke(
                Rect::from_center_size(center, egui::vec2(16., 13.)),
                1.,
                s,
                egui::StrokeKind::Inside,
            );
            line((-3., -6.), (-3., 6.));
            line((-3., 2.), (8., 2.));
        }
        Icon::Save => {
            p.rect_stroke(
                Rect::from_center_size(center, egui::vec2(14., 14.)),
                1.,
                s,
                egui::StrokeKind::Inside,
            );
            p.rect_stroke(
                Rect::from_center_size(point(0., -4.), egui::vec2(7., 5.)),
                0.,
                s,
                egui::StrokeKind::Inside,
            );
            p.rect_stroke(
                Rect::from_center_size(point(0., 4.), egui::vec2(8., 6.)),
                0.,
                s,
                egui::StrokeKind::Inside,
            );
        }
    }
}
pub fn button(ui: &mut egui::Ui, icon: Icon, selected: bool, label: &str) -> egui::Response {
    button_with_width(ui, icon, selected, label, 23.)
}
pub(super) fn viewer_tool_button(ui: &mut egui::Ui, icon: Icon, selected: bool, label: &str) -> egui::Response {
    button_with_width(ui, icon, selected, label, 20.)
}
fn button_with_width(ui: &mut egui::Ui, icon: Icon, selected: bool, label: &str, width: f32) -> egui::Response {
    let response = ui.add_sized([width, 21.], egui::Button::new("").selected(selected));
    #[cfg(test)]
    if matches!(icon, Icon::FreezeMatte | Icon::PropagateMatte) {
        ui.data_mut(|data| data.insert_temp(egui::Id::new(("matte-inline-control", matches!(icon, Icon::PropagateMatte))),
            (response.rect, ui.clip_rect())));
    }
    #[cfg(test)]
    if matches!(icon,Icon::FourViews|Icon::Thirds|Icon::WireSphere|Icon::Region|Icon::Transparency|Icon::Controls3d|Icon::MotionPath){
        ui.data_mut(|d|d.insert_temp(egui::Id::new(("viewer-icon-rect",format!("{icon:?}"))),response.rect));
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    paint(
        ui,
        response.rect,
        icon,
        if selected {
            Color32::from_rgb(202, 214, 224)
        } else {
            Color32::from_gray(178)
        },
    );
    response.on_hover_text(label)
}
/// A fixed three-slot gutter. Even a row with no navigation centers its
/// diamond in the same slot as a row with previous and next controls.
pub(super) fn animation_controls(
    ui: &mut egui::Ui,
    key: Icon,
    label: &str,
    navigation: Option<[(bool, &str); 2]>,
) -> [egui::Response; 3] {
    let side = |ui: &mut egui::Ui, index, icon| {
        let (enabled, tip) = navigation.map_or((false, ""), |nav| nav[index]);
        animation_button(ui, icon, enabled, tip)
    };
    ui.spacing_mut().item_spacing.x = 2.;
    [
        side(ui, 0, Icon::KeyPrevious),
        animation_button(ui, key, true, label),
        side(ui, 1, Icon::KeyNext),
    ]
}

pub(super) fn animation_key(ui: &mut egui::Ui, key: Icon, label: &str) -> egui::Response {
    let [_, response, _] = animation_controls(ui, key, label, None);
    response
}

fn animation_button(ui: &mut egui::Ui, icon: Icon, enabled: bool, label: &str) -> egui::Response {
    if label.is_empty() {
        return ui
            .allocate_exact_size(egui::vec2(14., PROPERTY_ROW_HEIGHT), egui::Sense::hover())
            .1;
    }
    let response = ui
        .add_enabled_ui(enabled, |ui| {
            ui.add_sized(
                [14., PROPERTY_ROW_HEIGHT],
                egui::Button::new("").frame(false).sense(if matches!(icon,Icon::Keyframe|Icon::KeyframeSet|Icon::KeyframePartial)
                    && super::timeline_columns::collecting_rows(ui.ctx()){egui::Sense::click_and_drag()}else{egui::Sense::click()}),
            )
        })
        .inner;
    paint(
        ui,
        response.rect,
        icon,
        ui.style().interact(&response).fg_stroke.color,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    response.on_hover_text(label)
}

pub(super) fn keyframe_icon(set: bool) -> Icon {
    if set {
        Icon::KeyframeSet
    } else {
        Icon::Keyframe
    }
}

/// Horizontal gap shared by generic and transform property rows.
pub const PROPERTY_ROW_GAP: f32 = 4.0;
pub(super) const PROPERTY_ROW_HEIGHT: f32 = 22.0;
pub(super) const PROPERTY_ANIMATION_GUTTER: f32 = 46.0;

/// Desired x offset for property values, measured from the row content origin.
/// Keep at least 80 points for the value controls when the panel is narrow.
pub fn property_value_start(available_width: f32) -> f32 {
    let width = available_width.max(0.0);
    (width * 0.5)
        .max(130.0)
        .min((width - 80.0).max(0.0))
        .min(width)
}

/// Equal width for a grouped set of value fields, with the shared row gap
/// removed before division. Callers should use `add_sized` so each widget's
/// interaction rectangle follows the same bounded field geometry.
pub fn property_field_width(value_width: f32, count: usize) -> f32 {
    if count == 0 {
        return 0.0;
    }
    let gaps = PROPERTY_ROW_GAP * count.saturating_sub(1) as f32;
    ((value_width.max(0.0) - gaps) / count as f32).clamp(24.0, 84.0)
}

pub fn property_row<R>(ui: &mut egui::Ui, label: &str, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let width = ui.available_width();
    #[cfg(test)]
    let origin_x = ui.cursor().min.x;
    #[cfg(test)]
    let content_width = width;
    egui::Frame::new()
        .inner_margin(egui::Margin::ZERO)
        .show(ui, |ui| {
            ui.set_min_width(width.max(0.));
            ui.set_min_height(PROPERTY_ROW_HEIGHT);
            property_columns(
                ui,
                0.0,
                |_| {},
                |ui, label_width| {
                    let response = if label_width < 16.0 {
                        ui.allocate_exact_size(
                            egui::vec2(label_width, PROPERTY_ROW_HEIGHT),
                            egui::Sense::hover(),
                        )
                        .1
                    } else {
                        ui.add(
                            egui::Label::new(label)
                                .truncate()
                                .halign(egui::Align::LEFT)
                                .sense(egui::Sense::hover()),
                        )
                    };
                    let label_rect = response.rect;
                    response.on_hover_text(label);
                    #[cfg(test)]
                    ui.ctx().data_mut(|data| {
                        data.insert_temp(
                            egui::Id::new("property_row_style_test_geometry"),
                            (label_rect, ui.clip_rect(), origin_x, content_width),
                        );
                    });
                    #[cfg(not(test))]
                    let _ = label_rect;
                },
                body,
            )
        })
        .inner
}

/// Align value fields after an optional leading animation column.
pub(super) fn property_columns<R>(
    ui: &mut egui::Ui,
    leading_width: f32,
    leading: impl FnOnce(&mut egui::Ui),
    label: impl FnOnce(&mut egui::Ui, f32),
    body: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let width = ui.available_width();
    ui.horizontal(|ui| {
        let gap = PROPERTY_ROW_GAP;
        ui.spacing_mut().item_spacing.x = gap;
        if leading_width > 0.0 {
            ui.allocate_ui_with_layout(
                egui::vec2(leading_width, PROPERTY_ROW_HEIGHT),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_min_width(leading_width);
                    ui.spacing_mut().item_spacing.x = 2.0;
                    leading(ui);
                },
            );
        }
        let leading_end = leading_width + if leading_width > 0.0 { gap } else { 0.0 };
        let label_width = (property_value_start(width) - leading_end - gap).max(0.0);
        ui.allocate_ui_with_layout(
            egui::vec2(label_width, PROPERTY_ROW_HEIGHT),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_size(egui::vec2(label_width, PROPERTY_ROW_HEIGHT));
                label(ui, label_width);
            },
        );
        body(ui)
    })
    .inner
}

pub fn apply_text_edit_focus_visual(style: &mut egui::Style) {
    style.visuals.selection.stroke = egui::Stroke::new(1.0, Color32::WHITE);
}

#[derive(Clone, Copy)]
enum NumberFormat {
    Integer,
    F32,
    F64,
}
#[derive(Clone, Copy)]
struct NumberDrag {
    start: f64,
    preview: f64,
    multiplier: f64,
}

#[derive(Clone, Copy)]
enum NumberFocusTarget {
    Editor,
    Compact,
}

#[derive(Clone, Copy)]
struct NumberFocusHandoff {
    frame: u64,
    id: egui::Id,
    target: NumberFocusTarget,
}

/// Compact numeric field with staged click-to-edit and drag-to-scrub behavior.
pub(super) fn wrapped_degrees(value:f64)->f64{
    let angle=value.rem_euclid(360.);
    if angle==0.||angle>=360.{0.}else{angle}
}
pub struct Number<'a, N: egui::emath::Numeric> {
    value: &'a mut N,
    format: NumberFormat,
    fixed_width: Option<f32>,
    range: (f64, f64),
    cyclic_degrees: bool,
    speed: f64,
    prefix: String,
    suffix: String,
    allow_expression: bool,
    formula: Option<String>,
}
impl<'a, N: egui::emath::Numeric> Number<'a, N> {
    pub fn new(value: &'a mut N) -> Self {
        let format = if N::INTEGRAL {
            NumberFormat::Integer
        } else if std::any::type_name::<N>() == "f32" {
            NumberFormat::F32
        } else {
            NumberFormat::F64
        };
        Self {
            value,
            format,
            fixed_width: None,
            range: (N::MIN.to_f64(), N::MAX.to_f64()),
            cyclic_degrees: false,
            speed: 0.1,
            prefix: String::new(),
            suffix: String::new(),
            allow_expression: false,
            formula: None,
        }
    }
    pub fn fixed_width(mut self, width: f32) -> Self {
        self.fixed_width = Some(width.max(24.));
        self
    }
    pub fn speed(mut self, value: impl Into<f64>) -> Self {
        self.speed = value.into().abs();
        self
    }
    pub fn range<T: egui::emath::Numeric>(mut self, value: std::ops::RangeInclusive<T>) -> Self {
        self.range = ((*value.start()).to_f64(), (*value.end()).to_f64());
        self
    }
    /// Opt-in cyclic angle field. Existing finite ranges still clamp.
    pub fn wrap_degrees(mut self) -> Self {
        self.cyclic_degrees=true;
        self
    }
    fn constrained(&self,value:f64)->f64{
        if self.cyclic_degrees {wrapped_degrees(value)} else {value.clamp(self.range.0,self.range.1)}
    }
    pub fn prefix(mut self, value: impl Into<egui::WidgetText>) -> Self {
        self.prefix = value.into().text().to_owned();
        self
    }
    pub fn suffix(mut self, value: impl Into<egui::WidgetText>) -> Self {
        self.suffix = value.into().text().to_owned();
        self
    }
    /// Accept a syntactically valid scalar expression in place of a number.
    /// The caller consumes it with [`take_expression_submission`].
    pub fn expression(mut self, source: Option<&str>) -> Self {
        self.allow_expression = true;
        self.formula = source.map(str::to_owned);
        self
    }
    fn large_scalar(&self) -> bool {
        let span=self.range.1-self.range.0;
        !N::INTEGRAL && (1000. ..=1_000_000.).contains(&span)
            && self.range.0.abs()<=1_000_000. && self.range.1.abs()<=1_000_000.
    }
    fn scrub_speed(&self)->f64 {
        if !N::INTEGRAL && self.range==(0.,1.) { self.speed.min(0.005) }
        else if !N::INTEGRAL && self.range==(-1.,1.) { self.speed.min(0.01) }
        else if self.large_scalar() { self.speed.max(1.) }
        else { self.speed }
    }
    fn edit_text(&self) -> String {
        self.formula
            .clone()
            .unwrap_or_else(|| format_exact_number(self.value.to_f64(), self.format))
    }
}

pub fn take_expression_submission(ui: &egui::Ui, id: egui::Id) -> Option<String> {
    let mut source = None;
    ui.data_mut(|data| {
        source = data.get_temp::<String>(id.with("expression_submission"));
        data.remove::<String>(id.with("expression_submission"));
    });
    source
}
impl<N: egui::emath::Numeric> egui::Widget for Number<'_, N> {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let visible_width = ui.clip_rect().right() - ui.cursor().left();
        let width = self.fixed_width.unwrap_or_else(|| ui.available_width().min(visible_width).clamp(24.0, 88.0));
        let size = egui::vec2(width, ui.spacing().interact_size.y.max(18.0));
        let id = ui.next_auto_id();
        let viewport_key = ui.ctx().viewport_id().0;
        let order_key = viewport_key.with("number_field_order");
        let previous_order_key = viewport_key.with("number_field_previous_order");
        let frame = ui.ctx().cumulative_frame_nr();
        let focus_handoff_key = viewport_key.with("number_focus_handoff");
        let focus_handoff = ui.data(|data| data.get_temp::<NumberFocusHandoff>(focus_handoff_key));
        if focus_handoff.is_some_and(|handoff| frame > handoff.frame + 1) {
            ui.data_mut(|data| data.remove::<NumberFocusHandoff>(focus_handoff_key));
        }
        let mut order = ui
            .data(|data| data.get_temp::<(u64, Vec<egui::Id>)>(order_key))
            .unwrap_or((frame, Vec::new()));
        if order.0 != frame {
            ui.data_mut(|data| data.insert_temp(previous_order_key, order.1));
            order = (frame, Vec::new());
        }
        order.1.push(id);
        ui.data_mut(|data| data.insert_temp(order_key, order));
        let pending_target_key = viewport_key.with("number_tab_edit_target");
        let tab_edit_advance =
            ui.data(|data| data.get_temp::<egui::Id>(pending_target_key)) == Some(id);
        if tab_edit_advance {
            ui.data_mut(|data| data.remove::<egui::Id>(pending_target_key));
            ui.data_mut(|data| {
                data.insert_temp(id.with("editing"), true);
                data.insert_temp(id.with("select_all"), true);
                data.remove::<String>(id.with("expression_submission"));
                data.insert_temp(id.with("text"), self.edit_text());
            });
        }
        let editing = ui.data(|data| data.get_temp::<bool>(id.with("editing")).unwrap_or(false));
        let mut invalid =
            ui.data(|data| data.get_temp::<bool>(id.with("invalid")).unwrap_or(false));
        if editing {
            let (rect, mut response) = ui.allocate_exact_size(size, egui::Sense::hover());
            let mut text = ui.data(|data| {
                data.get_temp::<String>(id.with("text"))
                    .unwrap_or_else(|| format_exact_number(self.value.to_f64(), self.format))
            });
            let text_id = id.with("edit");
            let tab_focus_pending = focus_handoff.is_some_and(|handoff| {
                handoff.id == id
                    && matches!(handoff.target, NumberFocusTarget::Editor)
                    && frame == handoff.frame + 1
            }) || tab_edit_advance;
            // Seed the selection before TextEdit processes this frame's input.
            // Applying it after `ui.put` loses a simultaneous first-frame text
            // event (for example Enter followed by typed input).
            let select_all = ui.data(|data| {
                data.get_temp::<bool>(id.with("select_all"))
                    .unwrap_or(false)
            });
            if select_all {
                let mut state = egui::TextEdit::load_state(ui.ctx(), text_id).unwrap_or_default();
                state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(0),
                        egui::text::CCursor::new(text.chars().count()),
                    )));
                state.store(ui.ctx(), text_id);
                ui.data_mut(|data| data.remove::<bool>(id.with("select_all")));
            }
            if tab_focus_pending {
                // This editor is emitted in this pass, so its focus ID will
                // be present in the same AccessKit update.
                ui.memory_mut(|memory| memory.request_focus(text_id));
            }
            let edit_response = ui.put(
                rect,
                egui::TextEdit::singleline(&mut text)
                    .id(text_id)
                    .desired_width(size.x)
                    .margin(egui::vec2(3.0, 0.0)),
            );
            if tab_focus_pending && !tab_edit_advance {
                ui.data_mut(|data| data.remove::<NumberFocusHandoff>(focus_handoff_key));
            }
            // A newly focused TextEdit can process Enter and surrender focus
            // inside `ui.put`, leaving neither post-response focus flag set.
            // The handoff proves this editor was intentionally focused before
            // processing this frame's keyboard events.
            let active_this_frame =
                tab_focus_pending || edit_response.has_focus() || edit_response.lost_focus();
            let escape =
                active_this_frame && ui.input(|input| input.key_pressed(egui::Key::Escape));
            let enter = active_this_frame && ui.input(|input| input.key_pressed(egui::Key::Enter));
            let tab_advance = !tab_edit_advance
                && active_this_frame
                && ui.input(|input| input.key_pressed(egui::Key::Tab));
            if escape {
                invalid = false;
                ui.data_mut(|data| data.insert_temp(id.with("editing"), false));
                ui.data_mut(|data| data.remove::<String>(id.with("text")));
                ui.memory_mut(|memory| memory.surrender_focus(text_id));
                ui.data_mut(|data| {
                    data.insert_temp(
                        focus_handoff_key,
                        NumberFocusHandoff {
                            frame,
                            id,
                            target: NumberFocusTarget::Compact,
                        },
                    );
                });
            } else {
                ui.data_mut(|data| data.insert_temp(id.with("text"), text.clone()));
                if edit_response.lost_focus() || enter || tab_advance {
                    if tab_advance {
                        let previous = ui
                            .data(|data| data.get_temp::<Vec<egui::Id>>(previous_order_key))
                            .unwrap_or_default();
                        if let Some(index) = previous.iter().position(|candidate| *candidate == id)
                        {
                            let backwards = ui.input(|input| input.modifiers.shift);
                            let target_index = if backwards {
                                index.checked_sub(1)
                            } else if index + 1 < previous.len() {
                                Some(index + 1)
                            } else {
                                None
                            };
                            if let Some(target) = target_index.map(|target| previous[target]) {
                                ui.data_mut(|data| data.insert_temp(pending_target_key, target));
                            }
                        }
                    }
                    if let Some(parsed) = parse_number(&text, N::INTEGRAL) {
                        let next = N::from_f64(self.constrained(parsed));
                        if *self.value != next || self.formula.is_some() {
                            *self.value = next;
                            response.mark_changed();
                        }
                        if self.formula.is_some() {
                            ui.data_mut(|data| {
                                data.insert_temp(id.with("expression_submission"), String::new())
                            });
                        }
                        invalid = false;
                    } else if self.allow_expression
                        && aetherflow_headless::expressions::validate_source(
                            aetherflow_headless::expressions::field_source(&text),
                        )
                        .is_ok()
                    {
                        let source = aetherflow_headless::expressions::field_source(&text);
                        if self.formula.as_deref() != Some(source) {
                            ui.data_mut(|data| {
                                data.insert_temp(
                                    id.with("expression_submission"),
                                    source.to_owned(),
                                );
                            });
                        }
                        invalid = false;
                    } else {
                        invalid = true;
                    }
                    ui.data_mut(|data| data.insert_temp(id.with("editing"), false));
                    ui.data_mut(|data| data.remove::<String>(id.with("text")));
                    if enter && !tab_advance && edit_response.has_focus() {
                        ui.memory_mut(|memory| memory.surrender_focus(text_id));
                        ui.data_mut(|data| {
                            data.insert_temp(
                                focus_handoff_key,
                                NumberFocusHandoff {
                                    frame,
                                    id,
                                    target: NumberFocusTarget::Compact,
                                },
                            );
                        });
                    }
                } else if edit_response.changed() {
                    invalid = false;
                }
            }
            ui.data_mut(|data| data.insert_temp(id.with("invalid"), invalid));
            let stroke = if invalid {
                egui::Stroke::new(1.0, Color32::from_rgb(255, 112, 112))
            } else {
                egui::Stroke::new(1.0, Color32::WHITE)
            };
            ui.painter()
                .rect_stroke(rect, 2.0, stroke, egui::StrokeKind::Inside);
            if invalid {
                response = response.on_hover_text("Enter a valid finite number within the allowed range. The stored value was kept.");
            }
            response
        } else {
            let (rect, mut response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
            // The editing branch places a TextEdit through `Ui::put`, which
            // allocates a scoped child UI. Consume the same child-UI slot here
            // so following Number widgets keep stable IDs across edit mode.
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(rect)
                    .layout(egui::Layout::centered_and_justified(
                        egui::Direction::TopDown,
                    )),
                |_| {},
            );
            let accessibility_text = format!(
                "{}{}{}",
                self.prefix,
                format_exact_number(self.value.to_f64(), self.format),
                self.suffix
            );
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::DragValue,
                    true,
                    accessibility_text.clone(),
                )
            });
            let drag_key = id.with("drag");
            let mut drag = ui.data(|data| data.get_temp::<NumberDrag>(drag_key));
            let pressed_modifier_key = id.with("pressed_number_modifier");
            if response.hovered()
                && ui.input(|input| input.pointer.button_pressed(egui::PointerButton::Primary))
            {
                let multiplier=ui.input(|input| if input.modifiers.shift {0.1}
                    else if input.modifiers.alt && self.large_scalar(){10.}else{1.});
                ui.data_mut(|data| data.insert_temp(pressed_modifier_key, multiplier));
            }
            if response.drag_started() {
                let value = self.value.to_f64();
                let multiplier=ui.data(|data|data.get_temp::<f64>(pressed_modifier_key).unwrap_or(1.));
                drag = Some(NumberDrag {
                    start: value,
                    preview: value,
                    multiplier,
                });
            }
            if response.dragged() {
                if let Some(mut state) = drag {
                    let delta = response
                        .total_drag_delta()
                        .map_or(0.0, |delta| f64::from(delta.x));
                    state.preview = self.constrained(state.start + delta * self.scrub_speed() * state.multiplier);
                    let next = N::from_f64(state.preview);
                    if *self.value != next {
                        *self.value = next;
                        response.mark_changed();
                    }
                    drag = Some(state);
                }
            }
            if response.drag_stopped() {
                if let Some(state) = drag {
                    let next = N::from_f64(state.preview);
                    if *self.value != next {
                        *self.value = next;
                        response.mark_changed();
                    }
                }
                drag = None;
                ui.data_mut(|data| data.remove::<f64>(pressed_modifier_key));
            }
            ui.data_mut(|data| {
                if let Some(state) = drag {
                    data.insert_temp(drag_key, state);
                } else {
                    data.remove::<NumberDrag>(drag_key);
                }
            });
            let keyboard_edit = response.has_focus()
                && ui.input(|input| {
                    input.key_pressed(egui::Key::Enter) || input.key_pressed(egui::Key::Space)
                });
            if response.clicked() || keyboard_edit || tab_edit_advance {
                invalid = false;
                ui.data_mut(|data| {
                    data.insert_temp(id.with("editing"), true);
                    data.insert_temp(id.with("select_all"), true);
                    data.remove::<String>(id.with("expression_submission"));
                    data.insert_temp(id.with("text"), self.edit_text());
                });
                ui.data_mut(|data| {
                    data.insert_temp(
                        focus_handoff_key,
                        NumberFocusHandoff {
                            frame,
                            id,
                            target: NumberFocusTarget::Editor,
                        },
                    );
                });
            }
            let compact_focus_pending = focus_handoff.is_some_and(|handoff| {
                handoff.id == id
                    && matches!(handoff.target, NumberFocusTarget::Compact)
                    && frame == handoff.frame + 1
            });
            if compact_focus_pending {
                response.request_focus();
                ui.data_mut(|data| data.remove::<NumberFocusHandoff>(focus_handoff_key));
            }
            ui.data_mut(|data| data.insert_temp(id.with("invalid"), invalid));
            let shown = drag.map_or(self.value.to_f64(), |state| state.preview);
            let enabled = response.enabled();
            // Keep exactly the existing hit rectangle and value layout;
            // the recessed field identifies the entire editable target at rest.
            let (fill, stroke) = compact_number_visuals(
                ui.visuals(), invalid, enabled, response.hovered(),
                response.has_focus(), response.dragged(),
            );
            ui.painter().rect_filled(rect, 2.0, fill);
            let text_color = compact_number_text_color(response.has_focus(), enabled, ui.visuals());
            let display_text = format!(
                "{}{}{}",
                self.prefix,
                format_compact_number(shown),
                self.suffix
            );
            let mut layout = egui::text::LayoutJob::simple_singleline(
                display_text,
                ui.style().drag_value_text_style.resolve(ui.style()),
                text_color,
            );
            layout.wrap =
                egui::text::TextWrapping::truncate_at_width((rect.width() - 8.0).max(0.0));
            layout.wrap.break_anywhere = true;
            let galley = ui.painter().layout_job(layout);
            let text_position = rect.left_center() + egui::vec2(4.0, -galley.size().y * 0.5);
            ui.painter()
                .with_clip_rect(rect.shrink(2.0))
                .galley(text_position, galley, text_color);
            ui.painter()
                .rect_stroke(rect, 2.0, stroke, egui::StrokeKind::Inside);
            let mut tooltip =
                compact_number_tooltip(&self.prefix, shown, self.format, &self.suffix, invalid);
            tooltip.push_str("\nDrag to adjust · Shift for fine control · click to type");
            if self.large_scalar(){tooltip.push_str(" · Option/Alt for coarse control");}
            if self.allow_expression {
                tooltip.push_str("\nType a formula such as time * 10. Enter or Tab applies it.");
                if let Some(formula) = &self.formula {
                    tooltip.push_str("\nFormula: ");
                    tooltip.push_str(formula);
                }
            }
            response.on_hover_text(tooltip)
        }
    }
}
fn format_compact_number(value: f64) -> String {
    if value != 0.0 && (value.abs() < 0.0001 || value.abs() >= 1_000_000.0) {
        let text = format!("{value:.3e}");
        if let Some((mantissa, exponent)) = text.split_once('e') {
            let mut compact = mantissa.to_owned();
            while compact.contains('.') && compact.ends_with('0') {
                compact.pop();
            }
            if compact.ends_with('.') {
                compact.pop();
            }
            return format!("{compact}e{exponent}");
        }
        return text;
    }
    let mut text = format!("{value:.4}");
    while text.contains('.') && text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    text
}

fn compact_number_text_color(focused: bool, enabled: bool, visuals: &egui::Visuals) -> Color32 {
    if !enabled {
        visuals.gray_out(Color32::from_rgb(164, 190, 208))
    } else if focused {
        Color32::WHITE
    } else {
        Color32::from_rgb(164, 190, 208)
    }
}

fn compact_number_visuals(
    visuals: &egui::Visuals,
    invalid: bool,
    enabled: bool,
    hovered: bool,
    focused: bool,
    dragging: bool,
) -> (Color32, egui::Stroke) {
    let (fill, edge) = if enabled && dragging {
        (visuals.widgets.active.bg_fill, visuals.widgets.active.bg_stroke.color)
    } else if enabled && hovered {
        (visuals.widgets.hovered.bg_fill, visuals.widgets.hovered.bg_stroke.color)
    } else {
        (visuals.extreme_bg_color, visuals.window_stroke.color)
    };
    let fill = if enabled { fill } else { visuals.gray_out(fill) };
    let edge = if enabled { edge } else { visuals.gray_out(edge) };
    let stroke = if invalid {
        egui::Stroke::new(1.0, Color32::from_rgb(255, 112, 112))
    } else if enabled && focused {
        egui::Stroke::new(1.5, Color32::WHITE)
    } else {
        egui::Stroke::new(1.0, edge)
    };
    (fill, stroke)
}

fn compact_number_tooltip(
    prefix: &str,
    value: f64,
    format: NumberFormat,
    suffix: &str,
    invalid: bool,
) -> String {
    let full_value = format!("{prefix}{}{suffix}", format_exact_number(value, format));
    if invalid {
        format!("Invalid input was rejected. Stored value: {full_value}")
    } else {
        full_value
    }
}
fn format_exact_number(value: f64, format: NumberFormat) -> String {
    match format {
        NumberFormat::Integer => format!("{value:.0}"),
        NumberFormat::F32 => format!("{}", value as f32),
        NumberFormat::F64 => value.to_string(),
    }
}
fn parse_number(text: &str, integral: bool) -> Option<f64> {
    let normalized = text
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| if c == '−' { '-' } else { c })
        .collect::<String>();
    let value = normalized.parse::<f64>().ok()?;
    (value.is_finite() && (!integral || value.fract() == 0.0)).then_some(value)
}

pub fn visibility(ui: &mut egui::Ui, visible: bool) -> egui::Response {
    let label = if visible {
        "Hide layer · currently visible / audio enabled"
    } else {
        "Show layer · currently hidden / audio muted"
    };
    let response = ui.add_sized([22., 22.], egui::Button::new("").frame(false));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    paint(
        ui,
        response.rect,
        if visible { Icon::Eye } else { Icon::EyeOff },
        if visible {
            Color32::from_gray(200)
        } else {
            Color32::from_gray(100)
        },
    );
    response.on_hover_text(label)
}

/// Linear RGB color swatch. Only commit on edits to preserve f64 source precision.
pub(super) fn color_picker(ui: &mut egui::Ui, value: &mut [f64; 3]) -> bool {
    let mut rgb = value.map(|v| v as f32);
    if ui.color_edit_button_rgb(&mut rgb).changed() {
        *value = rgb.map(f64::from);
        true
    } else {
        false
    }
}

/// Chroma-screen values are gamma-encoded sRGB, unlike scene material colors.
pub(super) fn srgb_color_picker(ui: &mut egui::Ui, value: &mut [f64; 3]) -> bool {
    let mut rgb = value.map(|v| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    });
    if color_picker(ui, &mut rgb) {
        *value = rgb
            .map(|v| {
                if v <= 0.0031308 {
                    v * 12.92
                } else {
                    1.055 * v.powf(1. / 2.4) - 0.055
                }
            })
            .map(|v| v.clamp(0., 1.));
        true
    } else {
        false
    }
}

/// Shared material-model controls for ordinary objects and named text materials.
/// Artist-facing dielectric normal-incidence reflectance, exactly tied
/// to the existing IOR used by the shader. Metals instead use base color.
pub fn dielectric_reflectivity(ui:&mut egui::Ui,s:&mut aetherflow_headless::lighting::Surface) {
    let mut percent=aetherflow_headless::pbr::dielectric_f0(s.ior)*100.;
    let active=s.metallic<1. || s.maps.metallic.is_some();
    property_row(ui,"Reflectivity (F0)",|ui| {
        let response=ui.add_enabled(active,Number::new(&mut percent).range(0. ..=25.).speed(0.1).suffix("%"))
            .on_hover_text("Dielectric reflectance at normal incidence; edits the same IOR value. Metallic reflection uses the material base color.");
        if response.changed(){s.ior=aetherflow_headless::pbr::ior_from_dielectric_f0(percent/100.);}
    });
}
pub fn material_model(ui: &mut egui::Ui, s: &mut aetherflow_headless::lighting::Surface) {
    use aetherflow_headless::lighting::Model;
    egui::ComboBox::from_id_salt("surface-model")
        .selected_text(match s.model {
            Model::Conventional => "Conventional",
            Model::MetallicRoughness => "Metallic / Roughness",
            Model::Holdout => "Alpha / Holdout",
        })
        .show_ui(ui, |ui| {
            ui.add_enabled_ui(s.maps.is_empty(), |ui| {
                ui.selectable_value(&mut s.model, Model::Conventional, "Conventional");
            });
            ui.selectable_value(
                &mut s.model,
                Model::MetallicRoughness,
                "Metallic / Roughness",
            );
            ui.add_enabled_ui(aetherflow_headless::lighting::holdout_surface_compatible(s),|ui|{
                ui.selectable_value(&mut s.model,Model::Holdout,"Alpha / Holdout");
            });
        });
    if s.model==Model::Holdout {
        ui.small("Cuts farther geometry in the same 3D group to transparent. Leaves lower 2D layers; no shadow or secondary-ray participation. Layout shows geometry.");
    }
    if s.model == Model::MetallicRoughness {
        let response=property_row(ui, "Metallic", |ui| {
            ui.add(Number::new(&mut s.metallic).range(0. ..=1.).speed(0.01))
        });
        #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new("shaded-thumbnail-metallic-control"), response.rect));
        let _=response;
        property_row(ui, "IOR", |ui| {
            ui.add(Number::new(&mut s.ior).range(1. ..=3.).speed(0.01));
        });
        dielectric_reflectivity(ui,s);
    }
}

#[cfg(test)]
mod property_style_tests {
    use super::*;
    #[test]
    fn numeric_field_has_bounded_idle_hover_and_disabled_paint() {
        let ctx=egui::Context::default();
        ctx.all_styles_mut(|style|{super::super::theme::apply(style);style.animation_time=0.;});
        let mut value=12.5_f64;
        let frame=|value:&mut f64,events,enabled|{
            let mut rect=Rect::NOTHING;
            let output=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(260.,120.))),events,focused:true,..Default::default()},|ui|{
                ui.label("Static 99");
                rect=ui.add_enabled(enabled,Number::new(value).fixed_width(60.)).rect;
            });(rect,output)
        };
        let state=|r:Rect,out:&egui::FullOutput|{
            let fills=out.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Rect(q) if q.rect==r&&q.fill!=Color32::TRANSPARENT=>Some(q.fill),_=>None}).collect::<Vec<_>>();
            let borders=out.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Rect(q) if q.rect==r&&q.stroke.width>0.=>Some(q.stroke),_=>None}).collect::<Vec<_>>();
            assert_eq!(fills.len(),1,"numeric target has one visible filled field");
            assert_eq!(borders.len(),1,"numeric target has one inside stroke");
            (fills[0],borders[0])
        };
        let(r,initial)=frame(&mut value,vec![],true);
        let idle=state(r,&initial);assert_eq!(idle.1.width,1.);
        let (hover_rect,hover)=frame(&mut value,vec![egui::Event::PointerMoved(r.center())],true);
        assert_eq!(r,hover_rect);let hovered=state(r,&hover);assert_ne!(hovered,idle);
        let (disabled_rect,disabled)=frame(&mut value,vec![],false);assert_eq!(r,disabled_rect);
        let muted=state(r,&disabled);assert_ne!(muted,idle);assert_ne!(muted,hovered);
        assert_eq!(value,12.5,"pure appearance does not mutate numeric data");
    }


    #[test]
    fn grouped_property_fields_fit_narrow_vector_rows() {
        let ctx = egui::Context::default();
        let mut values = [1.0_f32, 2.0, 3.0];
        let mut field_rects = Vec::new();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(260.0, 120.0),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    property_row(ui, "Position", |ui| {
                        let field_width = property_field_width(ui.available_width(), 3);
                        for value in &mut values {
                            field_rects.push(
                                ui.add_sized(
                                    [field_width, PROPERTY_ROW_HEIGHT],
                                    Number::new(value),
                                )
                                .rect,
                            );
                        }
                    });
                });
            },
        );
        output.textures_delta.clear();
        let (_, clip_rect, _, _) = ctx
            .data(|data| {
                data.get_temp::<(Rect, Rect, f32, f32)>(egui::Id::new(
                    "property_row_style_test_geometry",
                ))
            })
            .expect("property-row geometry recorded");
        assert_eq!(field_rects.len(), 3);
        assert!(field_rects
            .iter()
            .all(|rect| clip_rect.contains_rect(*rect)));
        assert!(field_rects[2].right() <= clip_rect.right());
        assert!(field_rects.iter().all(|rect| rect.width() >= 24.0));
    }

    #[test]
    fn property_row_number_bounds_fit_narrow_and_wide_panels() {
        for width in [100.0, 260.0, 360.0, 720.0] {
            let ctx = egui::Context::default();
            let mut value = 12.5_f32;
            let mut number_rect = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 120.0),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        property_row(ui, "A deliberately long property name", |ui| {
                            number_rect = Some(ui.add(Number::new(&mut value)).rect);
                        });
                    });
                },
            );
            output.textures_delta.clear();
            let (label_rect, clip_rect, origin_x, available_width) = ctx
                .data(|data| {
                    data.get_temp::<(Rect, Rect, f32, f32)>(egui::Id::new(
                        "property_row_style_test_geometry",
                    ))
                })
                .expect("property-row label geometry recorded");
            let number_rect = number_rect.expect("number control laid out");
            let expected_start = origin_x + property_value_start(available_width);
            assert!(
                clip_rect.contains_rect(label_rect),
                "label escaped the clip at {width}px"
            );
            assert!(
                clip_rect.contains_rect(number_rect),
                "number escaped the clip at {width}px"
            );
            assert!(
                (number_rect.left() - expected_start).abs() <= 0.5,
                "value column began at {}, expected {expected_start} at {width}px",
                number_rect.left()
            );
            assert!(number_rect.width() <= 88.0);
            if width == 260.0 {
                let label_text_x = output
                    .shapes
                    .iter()
                    .find_map(|clipped| match &clipped.shape {
                        egui::Shape::Text(text)
                            if text.galley.text().starts_with("A deliberately long") =>
                        {
                            Some(text.pos.x)
                        }
                        _ => None,
                    })
                    .expect("property label text shape");
                assert!(
                    (label_text_x - label_rect.left()).abs() < 0.5,
                    "label text starts at {label_text_x}, expected column left {}",
                    label_rect.left()
                );
            }
            assert!(
                available_width - property_value_start(available_width) >= 80.0
                    || available_width < 80.0,
                "property row did not reserve its narrow value budget at {width}px"
            );
        }
    }

    #[test]
    fn narrow_number_text_is_elided_and_clipped_while_editor_keeps_full_value() {
        let ctx = egui::Context::default();
        let mut value = 380.2323_f64;
        let mut field_rect = None;
        let mut field_id = None;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(160.0, 100.0),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let response = ui.add_sized(
                        [32.0, PROPERTY_ROW_HEIGHT],
                        Number::new(&mut value).prefix("X ").suffix("%"),
                    );
                    field_rect = Some(response.rect);
                    field_id = Some(response.id);
                });
            },
        );
        let field_rect = field_rect.expect("number field laid out");
        let field_id = field_id.expect("number field ID captured");
        let text_shape = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.elided => {
                    Some((clipped.clip_rect, text.pos, text.galley.clone()))
                }
                _ => None,
            })
            .expect("compact number text should elide in a 32px field");
        assert!(text_shape.0.right() <= field_rect.right());
        assert!(text_shape.0.left() >= field_rect.left());
        assert!(text_shape.1.x >= text_shape.0.left());
        assert!(text_shape.1.x + text_shape.2.size().x <= text_shape.0.right() + 0.5);
        assert_eq!(
            compact_number_tooltip("X ", value, NumberFormat::F64, "%", false),
            "X 380.2323%"
        );
        output.textures_delta.clear();

        ctx.data_mut(|data| data.insert_temp(field_id.with("editing"), true));
        ctx.memory_mut(|memory| memory.request_focus(field_id.with("edit")));
        let mut focused_output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(160.0, 100.0),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.add_sized(
                        [32.0, PROPERTY_ROW_HEIGHT],
                        Number::new(&mut value).prefix("X ").suffix("%"),
                    );
                });
            },
        );
        focused_output.textures_delta.clear();
        let edit_text = ctx.data(|data| data.get_temp::<String>(field_id.with("text")));
        assert_eq!(edit_text.as_deref(), Some("380.2323"));
        assert!(ctx.memory(|memory| memory.has_focus(field_id.with("edit"))));
    }
}
