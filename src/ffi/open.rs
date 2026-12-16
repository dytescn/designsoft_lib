//! `post_open`：通过 COM 接口打开本地设计文件。

use crate::ffi::codes;
use crate::ffi::common::parse_request;
use crate::utils::apps::{self, ComApp, OpenMethod};
use crate::utils::cdr;
use crate::utils::cjson::{write_error, write_success};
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
        "dwg" | "dxf" => Some("autocad"),
        _ => None,
    }
}

/// 按设计软件对应的 COM 接口打开本地文件。
///
/// 当前只有 CorelDRAW 提供 COM 文档接口（`cdrsdk` 的 `OpenDocument`）；其它路由
/// 返回 `500200` 并说明尚不支持 COM 打开，**不会退化为启动进程**。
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

    match apps::resolve(&keyword).map(|entry| entry.open) {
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
                    }),
                ),
                Err(error) => write_error(json_out, codes::OPERATION_FAILED, &error),
            }
        }
        Some(_) => write_error(
            json_out,
            codes::OPERATION_FAILED,
            &format!("software '{keyword}' does not support COM open"),
        ),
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
        assert_eq!(keyword_from_extension("noext"), None);
    }
}
