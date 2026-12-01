use modulus_resolver::{Coordinate, MavenResolver, Progress, Repository, Resolution};

fn coordinate(value: &str) -> Coordinate {
    Coordinate::parse(value).unwrap_or_else(|error| panic!("{error}"))
}

fn pom(group: &str, artifact: &str, version: &str, body: &str) -> String {
    format!("<project><groupId>{group}</groupId><artifactId>{artifact}</artifactId><version>{version}</version>{body}</project>")
}

fn dependency(group: &str, artifact: &str, version: &str, extra: &str) -> String {
    format!("<dependency><groupId>{group}</groupId><artifactId>{artifact}</artifactId><version>{version}</version>{extra}</dependency>")
}

fn resolve_all(resolver: &mut MavenResolver, roots: &[Coordinate], available: &[(&str, String)]) -> Resolution {
    for _ in 0..10 {
        match resolver.resolve(roots).unwrap_or_else(|error| panic!("{error}")) {
            Progress::Resolved(resolution) => return resolution,
            Progress::NeedPoms(requests) => {
                for request in requests {
                    let key = request.coordinate.to_string();
                    let body = available.iter().find(|(name, _)| *name == key).map(|(_, body)| body.as_bytes());
                    resolver.provide_pom(&request.coordinate, body).unwrap_or_else(|error| panic!("{error}"));
                }
            }
        }
    }
    panic!("resolution did not converge");
}

#[test]
fn resolves_transitively_with_nearest_wins_and_reports_conflicts() {
    let repositories = vec![Repository::new("fabric", "https://maven.fabricmc.net/").unwrap_or_else(|e| panic!("{e}"))];
    let mut resolver = MavenResolver::new(repositories);
    let poms = [
        ("org.example:app:1@pom", pom("org.example", "app", "1", &format!("<dependencies>{}{}{}{}</dependencies>",
            dependency("org.lib", "a", "1.0", ""),
            dependency("org.lib", "b", "2.0", "<exclusions><exclusion><groupId>org.bad</groupId><artifactId>bad</artifactId></exclusion></exclusions>"),
            dependency("org.test", "t", "1", "<scope>test</scope>"),
            dependency("org.opt", "o", "1", "<optional>true</optional>")))),
        ("org.lib:a:1.0@pom", pom("org.lib", "a", "1.0", &format!("<dependencies>{}</dependencies>", dependency("org.shared", "s", "1.1", "")))),
        ("org.lib:b:2.0@pom", pom("org.lib", "b", "2.0", &format!("<dependencies>{}{}{}</dependencies>",
            dependency("org.shared", "s", "1.2", ""),
            dependency("org.bad", "bad", "1", ""),
            dependency("org.lib", "rt", "1", "<scope>runtime</scope>")))),
        ("org.shared:s:1.1@pom", pom("org.shared", "s", "1.1", "")),
    ];
    let resolution = resolve_all(&mut resolver, &[coordinate("org.example:app:1")], &poms);
    let artifacts: Vec<String> = resolution.artifacts.iter().map(|a| a.coordinate.to_string()).collect();
    assert_eq!(artifacts, ["org.example:app:1", "org.lib:a:1.0", "org.lib:b:2.0", "org.shared:s:1.1"]);
    assert_eq!(resolution.conflicts.len(), 1);
    assert_eq!(resolution.conflicts[0].module, "org.shared:s");
    assert_eq!(resolution.conflicts[0].selected, "1.1");
    assert_eq!(resolution.conflicts[0].rejected, [("1.2".to_owned(), "org.lib:b:2.0".to_owned())]);
    assert!(resolution.missing_poms.is_empty());
    assert_eq!(resolution.artifacts[1].urls, ["https://maven.fabricmc.net/org/lib/a/1.0/a-1.0.jar"]);
}

#[test]
fn inherits_parent_properties_and_managed_versions() {
    let mut resolver = MavenResolver::new(Vec::new());
    let poms = [
        ("org.child:c:1@pom", "<project><parent><groupId>org.parent</groupId><artifactId>p</artifactId><version>5</version></parent><artifactId>c</artifactId><dependencies><dependency><groupId>org.x</groupId><artifactId>x</artifactId></dependency><dependency><groupId>org.y</groupId><artifactId>y</artifactId><version>${y.version}</version></dependency></dependencies></project>".to_owned()),
        ("org.parent:p:5@pom", "<project><groupId>org.parent</groupId><artifactId>p</artifactId><version>5</version><properties><y.version>3.3</y.version></properties><dependencyManagement><dependencies><dependency><groupId>org.x</groupId><artifactId>x</artifactId><version>7</version></dependency></dependencies></dependencyManagement></project>".to_owned()),
    ];
    let resolution = resolve_all(&mut resolver, &[coordinate("org.child:c:1")], &poms);
    let artifacts: Vec<String> = resolution.artifacts.iter().map(|a| a.coordinate.to_string()).collect();
    assert_eq!(artifacts, ["org.child:c:1", "org.x:x:7", "org.y:y:3.3"]);
    assert_eq!(resolution.missing_poms.len(), 2);
}

#[test]
fn refuses_insecure_repositories() {
    assert!(Repository::new("plain", "http://repo.example/").is_err());
}
