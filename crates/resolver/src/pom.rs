use std::collections::HashMap;

use quick_xml::Reader;
use quick_xml::events::Event;

use crate::ResolveError;

pub const MAX_POM_SIZE: usize = 1024 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PomDependency {
    pub group: String,
    pub artifact: String,
    pub version: Option<String>,
    pub scope: Option<String>,
    pub classifier: Option<String>,
    pub kind: Option<String>,
    pub optional: bool,
    pub exclusions: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pom {
    pub group: Option<String>,
    pub artifact: String,
    pub version: Option<String>,
    pub packaging: Option<String>,
    pub parent: Option<(String, String, String)>,
    pub properties: HashMap<String, String>,
    pub dependencies: Vec<PomDependency>,
    pub managed: Vec<PomDependency>,
}

#[derive(Default)]
struct ParentFields {
    group: String,
    artifact: String,
    version: String,
}

pub fn parse_pom(bytes: &[u8], label: &str) -> Result<Pom, ResolveError> {
    let invalid = |reason: String| ResolveError::InvalidPom { coordinate: label.to_owned(), reason };
    if bytes.len() > MAX_POM_SIZE {
        return Err(invalid("POM exceeds 1 MiB".into()));
    }
    let text = std::str::from_utf8(bytes).map_err(|_| invalid("not UTF-8".into()))?;
    if text.contains("<!ENTITY") {
        return Err(invalid("entity declarations are not allowed".into()));
    }
    let mut reader = Reader::from_str(text);
    let mut path: Vec<String> = Vec::new();
    let mut pom = Pom::default();
    let mut parent = ParentFields::default();
    let mut dependency = PomDependency::default();
    let mut exclusion = (String::new(), String::new());
    let mut content = String::new();
    loop {
        match reader.read_event().map_err(|error| invalid(error.to_string()))? {
            Event::Start(start) => {
                path.push(String::from_utf8_lossy(start.local_name().as_ref()).into_owned());
                content.clear();
            }
            Event::Text(text_event) => {
                content.push_str(&text_event.unescape().map_err(|error| invalid(error.to_string()))?);
            }
            Event::CData(data) => content.push_str(&String::from_utf8_lossy(&data)),
            Event::End(_) => {
                let value = content.trim().to_owned();
                content.clear();
                let segments: Vec<&str> = path.iter().map(String::as_str).collect();
                match segments.as_slice() {
                    ["project", "groupId"] => pom.group = Some(value),
                    ["project", "artifactId"] => pom.artifact = value,
                    ["project", "version"] => pom.version = Some(value),
                    ["project", "packaging"] => pom.packaging = Some(value),
                    ["project", "parent", "groupId"] => parent.group = value,
                    ["project", "parent", "artifactId"] => parent.artifact = value,
                    ["project", "parent", "version"] => parent.version = value,
                    ["project", "parent"] => {
                        let fields = std::mem::take(&mut parent);
                        pom.parent = Some((fields.group, fields.artifact, fields.version));
                    }
                    ["project", "properties", key] => {
                        pom.properties.insert((*key).to_owned(), value);
                    }
                    [.., "dependency", "exclusions", "exclusion", "groupId"] => exclusion.0 = value,
                    [.., "dependency", "exclusions", "exclusion", "artifactId"] => exclusion.1 = value,
                    [.., "dependency", "exclusions", "exclusion"] => dependency.exclusions.push(std::mem::take(&mut exclusion)),
                    [.., "dependency", "groupId"] => dependency.group = value,
                    [.., "dependency", "artifactId"] => dependency.artifact = value,
                    [.., "dependency", "version"] => dependency.version = Some(value),
                    [.., "dependency", "scope"] => dependency.scope = Some(value),
                    [.., "dependency", "classifier"] => dependency.classifier = Some(value),
                    [.., "dependency", "type"] => dependency.kind = Some(value),
                    [.., "dependency", "optional"] => dependency.optional = value == "true",
                    ["project", "dependencies", "dependency"] => pom.dependencies.push(std::mem::take(&mut dependency)),
                    ["project", "dependencyManagement", "dependencies", "dependency"] => {
                        pom.managed.push(std::mem::take(&mut dependency));
                    }
                    _ => {}
                }
                path.pop();
            }
            Event::DocType(_) => return Err(invalid("DOCTYPE declarations are not allowed".into())),
            Event::Eof => break,
            _ => {}
        }
    }
    if pom.artifact.is_empty() {
        return Err(invalid("missing artifactId".into()));
    }
    Ok(pom)
}

pub fn interpolate(value: &str, properties: &HashMap<String, String>) -> String {
    let mut output = value.to_owned();
    for _ in 0..8 {
        let Some(start) = output.find("${") else { break };
        let Some(length) = output[start..].find('}') else { break };
        let key = &output[start + 2..start + length];
        let Some(replacement) = properties.get(key) else { break };
        output = format!("{}{}{}", &output[..start], replacement, &output[start + length + 1..]);
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    const POM: &str = r#"<?xml version="1.0"?>
<project xmlns="http://maven.apache.org/POM/4.0.0">
  <parent><groupId>org.example</groupId><artifactId>parent</artifactId><version>2</version></parent>
  <artifactId>child</artifactId>
  <properties><lib.version>1.4</lib.version></properties>
  <dependencyManagement><dependencies>
    <dependency><groupId>org.managed</groupId><artifactId>m</artifactId><version>9</version></dependency>
  </dependencies></dependencyManagement>
  <dependencies>
    <dependency><groupId>org.lib</groupId><artifactId>lib</artifactId><version>${lib.version}</version>
      <exclusions><exclusion><groupId>org.bad</groupId><artifactId>bad</artifactId></exclusion></exclusions>
    </dependency>
    <dependency><groupId>org.managed</groupId><artifactId>m</artifactId></dependency>
    <dependency><groupId>org.test</groupId><artifactId>t</artifactId><version>1</version><scope>test</scope><optional>true</optional></dependency>
  </dependencies>
</project>"#;

    #[test]
    fn parses_structure() {
        let pom = parse_pom(POM.as_bytes(), "child").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(pom.parent, Some(("org.example".into(), "parent".into(), "2".into())));
        assert_eq!(pom.dependencies.len(), 3);
        assert_eq!(pom.dependencies[0].exclusions, [("org.bad".to_owned(), "bad".to_owned())]);
        assert_eq!(interpolate(pom.dependencies[0].version.as_deref().unwrap_or(""), &pom.properties), "1.4");
        assert_eq!(pom.managed[0].version.as_deref(), Some("9"));
        assert!(pom.dependencies[2].optional);
    }

    #[test]
    fn rejects_entities_and_doctypes() {
        let bomb = r#"<?xml version="1.0"?><!DOCTYPE p [<!ENTITY a "aaaa">]><project><artifactId>&a;</artifactId></project>"#;
        assert!(parse_pom(bomb.as_bytes(), "x").is_err());
        assert!(parse_pom(b"<project><groupId>g</groupId></project>", "x").is_err());
    }
}
