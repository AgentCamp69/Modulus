use std::fmt;

use crate::ResolveError;

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Coordinate {
    pub group: String,
    pub artifact: String,
    pub version: String,
    pub classifier: Option<String>,
    pub extension: String,
}

fn valid_part(part: &str) -> bool {
    !part.is_empty()
        && part.len() <= 200
        && part.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
        && part != "."
        && part != ".."
}

impl Coordinate {
    pub fn parse(value: &str) -> Result<Self, ResolveError> {
        let invalid = || ResolveError::InvalidCoordinate(value.to_owned());
        let (body, extension) = match value.split_once('@') {
            Some((body, extension)) => (body, extension.to_owned()),
            None => (value, "jar".to_owned()),
        };
        let parts: Vec<&str> = body.split(':').collect();
        let (group, artifact, version, classifier) = match parts.as_slice() {
            [group, artifact, version] => (group, artifact, version, None),
            [group, artifact, version, classifier] => (group, artifact, version, Some((*classifier).to_owned())),
            _ => return Err(invalid()),
        };
        let coordinate = Self {
            group: (*group).to_owned(),
            artifact: (*artifact).to_owned(),
            version: (*version).to_owned(),
            classifier,
            extension,
        };
        coordinate.validate().map(|()| coordinate).map_err(|_| invalid())
    }

    pub fn new(group: &str, artifact: &str, version: &str) -> Result<Self, ResolveError> {
        Self::parse(&format!("{group}:{artifact}:{version}"))
    }

    fn validate(&self) -> Result<(), ResolveError> {
        let classifier_ok = self.classifier.as_deref().is_none_or(valid_part);
        if [&self.group, &self.artifact, &self.version, &self.extension].iter().all(|part| valid_part(part)) && classifier_ok {
            Ok(())
        } else {
            Err(ResolveError::InvalidCoordinate(self.to_string()))
        }
    }

    pub fn module(&self) -> String {
        format!("{}:{}", self.group, self.artifact)
    }

    pub fn with_version(&self, version: &str) -> Result<Self, ResolveError> {
        let coordinate = Self { version: version.to_owned(), ..self.clone() };
        coordinate.validate().map(|()| coordinate)
    }

    pub fn pom(&self) -> Self {
        Self { classifier: None, extension: "pom".into(), ..self.clone() }
    }

    pub fn path(&self) -> String {
        let classifier = self.classifier.as_deref().map(|c| format!("-{c}")).unwrap_or_default();
        format!(
            "{}/{}/{}/{}-{}{classifier}.{}",
            self.group.replace('.', "/"),
            self.artifact,
            self.version,
            self.artifact,
            self.version,
            self.extension
        )
    }
}

impl fmt::Display for Coordinate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}:{}", self.group, self.artifact, self.version)?;
        if let Some(classifier) = &self.classifier {
            write!(f, ":{classifier}")?;
        }
        if self.extension != "jar" {
            write!(f, "@{}", self.extension)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Coordinate;

    #[test]
    fn parses_and_formats() {
        let coordinate = Coordinate::parse("net.fabricmc:intermediary:1.21.1:v2").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(coordinate.path(), "net/fabricmc/intermediary/1.21.1/intermediary-1.21.1-v2.jar");
        assert_eq!(coordinate.pom().path(), "net/fabricmc/intermediary/1.21.1/intermediary-1.21.1.pom");
        assert_eq!(coordinate.to_string(), "net.fabricmc:intermediary:1.21.1:v2");
        let fabric = Coordinate::parse("net.fabricmc.fabric-api:fabric-api:0.116.18+1.21.1").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(fabric.path(), "net/fabricmc/fabric-api/fabric-api/0.116.18+1.21.1/fabric-api-0.116.18+1.21.1.jar");
    }

    #[test]
    fn rejects_traversal_and_garbage() {
        for value in ["a:b", "a:b:c:d:e", "a:..:1", "a/b:c:1", "a:b:1@../x", "a:b: 1"] {
            assert!(Coordinate::parse(value).is_err(), "{value}");
        }
    }
}
