//! `post_open`：打开本地设计文件。
//!
//! - CorelDRAW：通过 COM `OpenDocument` 打开；
//! - 便携 `design_soft` 包（CadCraft / DeckCraft / DesignCraft / EffectCraft / FilmCraft /
//!   LightCraft / PDFCraft / PhotoCraft / VectorCraft）：由 dytes 确保安装后启动 GUI，
//!   并把本地文件路径作为参数传给软件入口；
//! - 其余已安装软件：按注册表找到本地 exe 启动并传入文件路径。

use crate::ffi::codes;
use crate::ffi::common::parse_request;
use crate::utils::apps::{self, ComApp, OpenMethod};
use crate::utils::cdr;
use crate::utils::cjson::{write_error, write_success};
use crate::utils::pkg;
use crate::utils::status;
use serde::Deserialize;
use serde_json::json;
use std::ffi::{c_char, c_int};
use std::path::Path;

/// 请求体：`{ "path": "D:/a.cdr", "keyword"?: "coreldraw", "version"?: "26" }`。
#[derive(Deserialize)]
struct OpenRequest {
    path: String,
    keyword: Option<String>,
    version: Option<String>,
}

/// 未指定 `keyword` 时按文件扩展名推断设计软件关键字。
fn keyword_from_extension(path: &str) -> Option<&'static str> {
    let ext = Path::new(path)
        .extension()?
        .to_str()?
        .to_ascii_lowercase();
    match ext.as_str() {
        "cdr" => Some("coreldraw"),
        "psd" => Some("photoshop"),
        "ai" => Some("illustrator"),
        "indd" => Some("indesign"),
        "dwg" | "dxf" | "dwt" => Some("autocad"),
        "deckcraft" | "pptx" | "ppt" => Some("deckcraft"),
        "designcraft" | "idml" => Some("designcraft"),
        "ecproj" => Some("effectcraft"),
        "fcproj" | "fcmod" => Some("filmcraft"),
        "pcraft" => Some("photocraft"),
        "pdf" => Some("pdfcraft"),
        "vectorcraft" | "svg" | "svgz" => Some("vectorcraft"),
        "lightcraft" => Some("lightcraft"),
        _ => None,
    }
}

/// 打开本地设计文件：COM（CorelDRAW）/ 便携包（ArtCraft 系）/ 本地已安装软件。
#[unsafe(no_mangle)]
pub extern "C" fn post_open(json_in: *const c_char, json_out: *mut c_char) -> c_int {
    let req: OpenRequest = match parse_request(json_in, json_out) {
        Ok(req) => req,
        Err(ret) => return ret,
    };

    let path = req.path.trim().to_string();
    if path.is_empty() {
        return write_error(json_out, codes::EMPTY_PATH, "path is empty");
    }
    if !Path::new(&path).is_file() {
        return write_error(
            json_out,
            codes::OPERATION_FAILED,
            &format!("file not found: {path}"),
        );
    }

    let keyword = req
        .keyword
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .or_else(|| keyword_from_extension(&path).map(str::to_string));
    let Some(keyword) = keyword else {
        return write_error(
            json_out,
            codes::OPERATION_FAILED,
            "cannot infer software from file extension; keyword is required",
        );
    };

    let resolved = apps::resolve(&keyword);
    let app_name = resolved.map(|entry| entry.name).unwrap_or("");
    match resolved.map(|entry| entry.open) {
        Some(OpenMethod::Com(ComApp::CorelDraw)) => {
            match cdr::open_document(&path, req.version.as_deref()) {
                Ok(info) => write_success(
                    json_out,
                    "opened",
                    json!({
                        "path": path,
                        "keyword": "coreldraw",
                        "software": "CorelDRAW",
                        "version": info.version,
                        "version_major": info.version_major,
                        "document_count": info.document_count,
                        "via": "com",
                    }),
                ),
                Err(error) => write_error(json_out, codes::OPERATION_FAILED, &error),
            }
        }
        Some(OpenMethod::Package(package)) => {
            match pkg::open_file_in(package, Path::new("."), Path::new(&path)) {
                Ok(opened) => write_success(
                    json_out,
                    "opened",
                    json!({
                        "path": path,
                        "keyword": keyword,
                        "software": if app_name.is_empty() { package } else { app_name },
                        "package": package,
                        "version": opened.version,
                        "entry": opened.entry.as_str(),
                        "exe": opened.exe_path.to_string_lossy(),
                        "downloaded": opened.downloaded,
                        "via": "package",
                    }),
                ),
                Err(error) => write_error(json_out, codes::OPERATION_FAILED, &error),
            }
        }
        Some(OpenMethod::Installed) => {
            match status::launch_software_with_file(&keyword, req.version.as_deref(), &path) {
                Ok(()) => write_success(
                    json_out,
                    "opened",
                    json!({
                        "path": path,
                        "keyword": keyword,
                        "software": app_name,
                        "via": "installed",
                    }),
                ),
                Err(error) => write_error(json_out, codes::OPERATION_FAILED, &error),
            }
        }
        None => write_error(
            json_out,
            codes::OPERATION_FAILED,
            &format!("unsupported software: {keyword}"),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::keyword_from_extension;

    #[test]
    fn infers_keywords_from_extensions() {
        assert_eq!(keyword_from_extension("D:/a/263.CDR"), Some("coreldraw"));
        assert_eq!(keyword_from_extension("a.psd"), Some("photoshop"));
        assert_eq!(keyword_from_extension("a.ai"), Some("illustrator"));
        assert_eq!(keyword_from_extension("a.indd"), Some("indesign"));
        assert_eq!(keyword_from_extension("a.dwg"), Some("autocad"));
        assert_eq!(keyword_from_extension("a.noext"), None);
        assert_eq!(keyword_from_extension("a.deckcraft"), Some("deckcraft"));
        assert_eq!(keyword_from_extension("a.designcraft"), Some("designcraft"));
        assert_eq!(keyword_from_extension("a.ecproj"), Some("effectcraft"));
        assert_eq!(keyword_from_extension("a.fcproj"), Some("filmcraft"));
        assert_eq!(keyword_from_extension("a.pcraft"), Some("photocraft"));
        assert_eq!(keyword_from_extension("a.pdf"), Some("pdfcraft"));
        assert_eq!(keyword_from_extension("a.svg"), Some("vectorcraft"));
    }
}
