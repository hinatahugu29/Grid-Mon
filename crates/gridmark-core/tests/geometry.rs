use gridmark_core::geometry::{
    clip_polygon_to_rect, point_in_polygon, polygon_area, triangulate_polygon,
};

#[test]
fn point_in_polygon_inside_outside_edge() {
    let square = [[10.0, 10.0], [110.0, 10.0], [110.0, 110.0], [10.0, 110.0]];

    // 内側
    assert!(point_in_polygon([60.0, 60.0], &square));
    // 外側
    assert!(!point_in_polygon([5.0, 60.0], &square));
    assert!(!point_in_polygon([120.0, 120.0], &square));
    // 辺上・頂点上
    assert!(point_in_polygon([10.0, 60.0], &square));
    assert!(point_in_polygon([60.0, 10.0], &square));
    assert!(point_in_polygon([10.0, 10.0], &square));
}

#[test]
fn triangulate_concave_polygon_preserves_area() {
    // 凹型（矢じり／L字）ポリゴン
    let l_shape = [
        [0.0, 0.0],
        [100.0, 0.0],
        [100.0, 40.0],
        [40.0, 40.0],
        [40.0, 100.0],
        [0.0, 100.0],
    ];
    let expected = polygon_area(&l_shape);
    assert!((expected - 6400.0).abs() < 1e-6);

    let tris = triangulate_polygon(&l_shape);
    assert_eq!(tris.len(), l_shape.len() - 2);

    let tri_sum: f64 = tris
        .iter()
        .map(|&[a, b, c]| polygon_area(&[l_shape[a], l_shape[b], l_shape[c]]))
        .sum();
    assert!((tri_sum - expected).abs() < 1e-6);
}

#[test]
fn clip_polygon_to_rect_cuts_overflow() {
    let poly = [[-50.0, 10.0], [50.0, 10.0], [50.0, 110.0], [-50.0, 110.0]];
    let clipped = clip_polygon_to_rect(&poly, 0.0, 0.0, 100.0, 100.0);
    let area = polygon_area(&clipped);
    assert!((area - 50.0 * 90.0).abs() < 1e-6);
}
