#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WindowId(pub usize);

#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Window {
    pub id: WindowId,
    pub bounds: Rect,
}

#[derive(Clone, Copy, Debug)]
pub struct Surface {
    pub id: WindowId,
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub origin_left: f64,
}

// Input follows desktop stacking order, foreground first. Clipped span edges
// are not the window origin: covering part of a ledge must not carry the pet.
pub fn visible_tops(windows: &[Window], headroom: f64) -> Vec<Surface> {
    let mut tops = Vec::new();
    for (index, window) in windows.iter().enumerate() {
        let r = window.bounds;
        let mut spans = vec![(r.left, r.right)];
        for cover in &windows[..index] {
            let cover = cover.bounds;
            if cover.top > r.top || cover.bottom <= r.top - headroom {
                continue;
            }
            let mut exposed = Vec::new();
            for (left, right) in spans {
                if cover.right <= left || cover.left >= right {
                    exposed.push((left, right));
                } else {
                    if cover.left > left {
                        exposed.push((left, cover.left));
                    }
                    if cover.right < right {
                        exposed.push((cover.right, right));
                    }
                }
            }
            spans = exposed;
        }
        tops.extend(spans.into_iter().map(|(left, right)| Surface {
            id: window.id,
            left,
            top: r.top,
            right,
            origin_left: r.left,
        }));
    }
    tops
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flight_headroom_excludes_windows_that_overlap_the_body_above_a_ledge() {
        let target = Window {
            id: WindowId(1),
            bounds: Rect {
                left: 100.0,
                top: 500.0,
                right: 1000.0,
                bottom: 800.0,
            },
        };
        let mut cover = Window {
            id: WindowId(2),
            bounds: Rect {
                left: 300.0,
                top: 100.0,
                right: 700.0,
                bottom: 480.0,
            },
        };
        let ground = visible_tops(&[cover, target], 0.0);
        let span = ground.iter().find(|s| s.id == target.id).unwrap();
        assert_eq!((span.left, span.right), (100.0, 1000.0));
        let flight = visible_tops(&[cover, target], 190.0);
        let spans: Vec<_> = flight.iter().filter(|s| s.id == target.id).collect();
        assert_eq!(spans.len(), 2);
        assert_eq!((spans[0].left, spans[0].right), (100.0, 300.0));
        assert_eq!((spans[1].left, spans[1].right), (700.0, 1000.0));
        cover.bounds.bottom = 300.0;
        let flight = visible_tops(&[cover, target], 190.0);
        let span = flight.iter().find(|s| s.id == target.id).unwrap();
        assert_eq!((span.left, span.right), (100.0, 1000.0));
    }

    #[test]
    fn only_exposed_top_spans_can_support_the_dragon() {
        let target = Window {
            id: WindowId(1),
            bounds: Rect {
                left: -600.0,
                top: 400.0,
                right: 0.0,
                bottom: 800.0,
            },
        };
        let mut cover = Window {
            id: WindowId(2),
            bounds: Rect {
                left: -450.0,
                top: 200.0,
                right: -200.0,
                bottom: 550.0,
            },
        };
        let tops = visible_tops(&[cover, target], 0.0);
        let spans: Vec<_> = tops.iter().filter(|s| s.id == target.id).collect();
        assert_eq!(spans.len(), 2);
        assert_eq!((spans[0].left, spans[0].right), (-600.0, -450.0));
        assert_eq!((spans[1].left, spans[1].right), (-200.0, 0.0));
        assert!(spans.iter().all(|s| s.origin_left == -600.0));
        cover.bounds.left = -700.0;
        cover.bounds.right = 100.0;
        assert!(
            visible_tops(&[cover, target], 0.0)
                .iter()
                .all(|s| s.id != target.id)
        );
        cover.bounds.top = 450.0;
        let tops = visible_tops(&[cover, target], 0.0);
        let exposed = tops.iter().find(|s| s.id == target.id).unwrap();
        assert_eq!((exposed.left, exposed.right), (-600.0, 0.0));
        // Putting the other window behind the target cannot hide its top.
        assert_eq!(visible_tops(&[target, cover], 0.0)[0].id, target.id);
    }
}
