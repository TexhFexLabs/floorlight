//! 1.3 asset store through the hub (protocol 6, ADR 0068): an admin uploads a floor plan,
//! every role reads it back as grey pixels, a viewer may not upload, junk is refused.

mod support;

use floorlight_protocol::{ClientMsg, ServerMsg};
use floorlight_testkit::MockHubClient;
use support::{mock, start};

fn png(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbaImage::from_fn(w, h, |x, _| image::Rgba([(x % 256) as u8, 0, 0, 255]));
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

#[test]
fn admin_uploads_a_plan_and_a_viewer_reads_it() {
    let mock = mock();
    let hub = start(&mock, false);
    let mut admin = MockHubClient::connect_hello(&hub.url, Some(&hub.admin.token)).unwrap();
    admin
        .send(&ClientMsg::PutAsset {
            req: 7,
            name: "plan.png".into(),
            bytes: png(300, 200),
        })
        .unwrap();
    let stored = admin
        .recv_until(|m| matches!(m, ServerMsg::AssetStored { req: 7, .. }))
        .unwrap();
    let ServerMsg::AssetStored {
        result: Ok((id, px)),
        ..
    } = stored
    else {
        panic!("{stored:?}")
    };
    assert_eq!(px, (300, 200));
    assert_eq!(id.len(), 64);

    let mut viewer = MockHubClient::connect_hello(&hub.url, Some(&hub.viewer.token)).unwrap();
    viewer
        .send(&ClientMsg::GetAsset { id: id.clone() })
        .unwrap();
    let got = viewer
        .recv_until(|m| matches!(m, ServerMsg::Asset { .. }))
        .unwrap();
    let ServerMsg::Asset { id: gid, px, luma } = got else {
        unreachable!()
    };
    assert_eq!((gid, px, luma.len()), (id, (300, 200), 300 * 200));

    // a viewer may not upload; junk is refused with a notice
    viewer
        .send(&ClientMsg::PutAsset {
            req: 8,
            name: "x.png".into(),
            bytes: png(10, 10),
        })
        .unwrap();
    let refused = viewer
        .recv_until(|m| matches!(m, ServerMsg::Refused { .. }))
        .unwrap();
    assert!(matches!(refused, ServerMsg::Refused { ref what } if &**what == "put-asset"));
    admin
        .send(&ClientMsg::PutAsset {
            req: 9,
            name: "x.png".into(),
            bytes: b"junk".to_vec(),
        })
        .unwrap();
    let junk = admin
        .recv_until(|m| matches!(m, ServerMsg::AssetStored { req: 9, .. }))
        .unwrap();
    assert!(
        matches!(junk, ServerMsg::AssetStored { result: Err(ref n), .. } if &*n.key == "asset-not-an-image")
    );
    // an unknown id answers empty
    admin
        .send(&ClientMsg::GetAsset {
            id: "0".repeat(64).into(),
        })
        .unwrap();
    let none = admin
        .recv_until(|m| matches!(m, ServerMsg::Asset { .. }))
        .unwrap();
    assert!(matches!(none, ServerMsg::Asset { px: (0, 0), ref luma, .. } if luma.is_empty()));
}
