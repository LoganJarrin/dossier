//! App Store Connect API calls (read-only), through the integrations HTTP
//! client. URLs are written out literally so the JSON:API brackets
//! (`fields[apps]`) reach Apple unencoded; app ids are checked to be numeric
//! before they go into a URL.

use chrono::Utc;
use serde_json::Value;

use super::creds::Credentials;
use super::model::{AppInfo, BuildInfo, VersionInfo};
use super::{jwt, parse};
use crate::core::http;
use crate::core::error::{AppError, AppResult};

const BASE: &str = "https://api.appstoreconnect.apple.com/v1";
const SERVICE: &str = "App Store Connect";

async fn get(creds: &Credentials, url: &str) -> AppResult<Value> {
    let token = jwt::token(creds, Utc::now().timestamp())?;
    let req = http::API.get(url).bearer_auth(token);
    http::get_json(SERVICE, req).await
}

fn check_app_id(id: &str) -> AppResult<()> {
    if parse::is_app_id(id) {
        Ok(())
    } else {
        Err(AppError::External("App Store Connect returned an app id Dossier does not recognise.".into()))
    }
}

/// Every app the key can see.
pub async fn apps(creds: &Credentials) -> AppResult<Vec<AppInfo>> {
    let v = get(creds, &format!("{BASE}/apps?fields[apps]=name,bundleId,sku&limit=50")).await?;
    Ok(parse::parse_apps(&v))
}

/// The app's five newest App Store versions, newest first.
pub async fn versions(creds: &Credentials, app_id: &str) -> AppResult<Vec<VersionInfo>> {
    check_app_id(app_id)?;
    let url = format!(
        "{BASE}/apps/{app_id}/appStoreVersions?limit=5\
         &fields[appStoreVersions]=versionString,appStoreState,appVersionState,platform,createdDate,releaseType"
    );
    Ok(parse::parse_versions(&get(creds, &url).await?))
}

/// The app's five newest builds with their marketing version, newest first.
pub async fn builds(creds: &Credentials, app_id: &str) -> AppResult<Vec<BuildInfo>> {
    check_app_id(app_id)?;
    let url = format!(
        "{BASE}/builds?filter[app]={app_id}&sort=-uploadedDate&limit=5\
         &fields[builds]=version,uploadedDate,processingState,expired,preReleaseVersion\
         &include=preReleaseVersion&fields[preReleaseVersions]=version"
    );
    Ok(parse::parse_builds(&get(creds, &url).await?))
}
