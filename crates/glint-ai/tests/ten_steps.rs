//! Request bytes of a ten-step task. Uses only the API that every version has, so old versions can run it too.
mod server;

use server::*;

#[tokio::test]
async fn ten_steps() {
    for ws in [false, true] {
        let s = serve(ws, |n, _| call_reply(n)).await;
        let p = s.provider("openai");
        let mut req = goal("Goal: x");
        // The size of a 1280 pixel screenshot.
        let image = vec![7; 120_000];
        req.messages[1].images = vec![image.clone()];
        // About the size of the real prompt and tools.
        req.messages[0].text = "p".repeat(1500);
        req.tools[0].description = "t".repeat(2000);
        for _ in 0..10 {
            let events = collect(p.as_ref(), &req).await;
            next_turn(&mut req, &events, image.clone());
        }
        let seen = s.seen();
        assert_eq!(seen.len(), 10);
        let image_bytes = 160_000 * 10;
        println!(
            "server with WebSocket: {ws}. bytes: {:?}. total {}, without screenshots {}",
            seen.iter().map(|s| s.bytes).collect::<Vec<_>>(),
            seen.iter().map(|s| s.bytes).sum::<usize>(),
            seen.iter().map(|s| s.bytes).sum::<usize>() - image_bytes,
        );
    }
}
