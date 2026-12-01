use std::process::Command;

use modulus_resolver::{Coordinate, MavenResolver, Progress, Repository};

fn fetch(url: &str) -> Option<Vec<u8>> {
    let output = Command::new("curl").args(["-sf", "--max-time", "30", url]).output().ok()?;
    output.status.success().then_some(output.stdout)
}

#[test]
#[ignore = "downloads POMs from maven.fabricmc.net; run with --ignored"]
fn resolves_real_fabric_api() {
    let repository = Repository::new("fabric", "https://maven.fabricmc.net").unwrap_or_else(|e| panic!("{e}"));
    let mut resolver = MavenResolver::new(vec![repository]);
    let root = Coordinate::parse("net.fabricmc.fabric-api:fabric-api:0.116.18+1.21.1").unwrap_or_else(|e| panic!("{e}"));
    let mut rounds = 0;
    let resolution = loop {
        rounds += 1;
        match resolver.resolve(std::slice::from_ref(&root)).unwrap_or_else(|e| panic!("{e}")) {
            Progress::Resolved(resolution) => break resolution,
            Progress::NeedPoms(requests) => {
                for request in requests {
                    let body = request.urls.iter().find_map(|url| fetch(url));
                    resolver.provide_pom(&request.coordinate, body.as_deref()).unwrap_or_else(|e| panic!("{e}"));
                }
            }
        }
    };
    println!("{} artifacts in {rounds} rounds, {} conflicts, {} without POM", resolution.artifacts.len(), resolution.conflicts.len(), resolution.missing_poms.len());
    for artifact in resolution.artifacts.iter().take(4) {
        println!("  {} (depth {}, via {})", artifact.coordinate, artifact.depth, artifact.requested_by);
    }
    assert!(resolution.artifacts.len() > 40);
    assert!(resolution.artifacts.iter().any(|a| a.coordinate.artifact == "fabric-lifecycle-events-v1"));
    assert!(resolution.missing_poms.is_empty());
}
