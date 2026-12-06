//! Version information handler

use crate::{models::VersionInfo, WebResult};
use axum::response::Json;

/// Get version information
pub async fn get_version() -> WebResult<Json<VersionInfo>> {
    let version_info = VersionInfo {
        version: env!("CARGO_PKG_VERSION").to_string(),
        build_timestamp: option_env!("BUILD_TIMESTAMP")
            .unwrap_or("unknown")
            .to_string(),
        git_commit: option_env!("GIT_COMMIT").unwrap_or("unknown").to_string(),
        rust_version: option_env!("RUST_VERSION")
            .unwrap_or(env!("CARGO_PKG_RUST_VERSION"))
            .to_string(),
        features: get_enabled_features(),
    };

    Ok(Json(version_info))
}

/// Get list of enabled features
fn get_enabled_features() -> Vec<String> {
    let mut features = vec![
        // Core features
        "static-analysis".to_string(),
        "multi-language".to_string(),
        "rest-api".to_string(),
        // Optional features
        #[cfg(feature = "database")]
        "database".to_string(),
        #[cfg(feature = "auth")]
        "authentication".to_string(),
        #[cfg(feature = "metrics")]
        "metrics".to_string(),
        // Language support
        "java".to_string(),
        "javascript".to_string(),
        "python".to_string(),
        "sql".to_string(),
        "bash".to_string(),
        // Analysis features
        "pattern-matching".to_string(),
        "security-scanning".to_string(),
        "code-quality".to_string(),
        // Output formats
        "json-output".to_string(),
        "sarif-output".to_string(),
        "xml-output".to_string(),
    ];

    features.sort();
    features
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_get_version() {
        let result = get_version().await;
        assert!(result.is_ok());

        let version_info = result.unwrap().0;
        assert!(!version_info.version.is_empty());
        assert!(!version_info.features.is_empty());
        assert!(version_info
            .features
            .contains(&"static-analysis".to_string()));
    }

    #[test]
    fn test_get_enabled_features() {
        let features = get_enabled_features();
        assert!(!features.is_empty());
        assert!(features.contains(&"static-analysis".to_string()));
        assert!(features.contains(&"multi-language".to_string()));
        assert!(features.contains(&"java".to_string()));

        // Features should be sorted
        let mut sorted_features = features.clone();
        sorted_features.sort();
        assert_eq!(features, sorted_features);
    }
}
