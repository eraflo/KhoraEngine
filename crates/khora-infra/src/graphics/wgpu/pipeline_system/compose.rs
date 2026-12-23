// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! Composing one shader source, and saying where its error is.

use std::collections::HashMap;

use khora_core::renderer::error::RenderError;
use naga_oil::compose::preprocess::Preprocessor;
use naga_oil::compose::{
    get_preprocessor_data, Composer, ComposerError, ComposerErrorInner, ErrSource,
    ImportDefinition, NagaModuleDescriptor, ShaderDefValue, ShaderType,
};

use super::backend_err;

/// Composes the shader source of `path` with `defs`, and with the libs `also`
/// names on top of those it imports.
///
/// # Errors
///
/// Fails when `source` does not compose or compile (see [`compose_err`]).
pub(super) fn compose_module(
    composer: &mut Composer,
    path: &str,
    source: &str,
    mut defs: HashMap<String, ShaderDefValue>,
    also: &[ImportDefinition],
) -> Result<naga::Module, RenderError> {
    let source = unix_lines(source);
    let (_, _, defined) = get_preprocessor_data(&source);
    defs.extend(defined);
    let source = expand_defs(&source, &defs);
    composer
        .make_naga_module(NagaModuleDescriptor {
            source: &source,
            file_path: path,
            shader_defs: defs,
            shader_type: ShaderType::Wgsl,
            additional_imports: also,
        })
        .map_err(|error| compose_err(composer, path, error))
}

/// Returns `source` with each line ended by `\n` alone.
///
/// `naga_oil` counts one byte an ending, so with `\r\n` an error names a line
/// too far up.
pub(super) fn unix_lines(source: &str) -> String {
    source.replace("\r\n", "\n")
}

/// Returns `source` with the value of each of `defs` in place of its `#{NAME}`.
///
/// `naga_oil` does the same, but counts the positions of its errors after it
/// and shows them in the text before it, on a line too far up.
fn expand_defs(source: &str, defs: &HashMap<String, ShaderDefValue>) -> String {
    let mut expanded = source.to_owned();
    for (name, value) in defs {
        let value = match value {
            ShaderDefValue::Bool(value) => value.to_string(),
            ShaderDefValue::Int(value) => value.to_string(),
            ShaderDefValue::UInt(value) => value.to_string(),
        };
        expanded = expanded.replace(&format!("#{{{name}}}"), &value);
    }
    expanded
}

/// Returns `error`, which `composer` gave for the shader source of `path`,
/// saying where it is: the path, the line, its text and the reason.
pub(super) fn compose_err(
    composer: &Composer,
    path: &str,
    mut error: ComposerError,
) -> RenderError {
    if let ErrSource::Constructing { source: shown, .. } = &mut error.source {
        if is_placed_without_directives(&error.inner) {
            if let Ok((counted, _)) = Preprocessor::default().extract_wgsl_directives(shown) {
                *shown = counted;
            }
        }
    }
    let located = written_modules(&error.emit_to_string(composer));
    backend_err(&format!("{path} does not compose:\n{}", located.trim_end()))
}

/// Returns `text` with the path of each module `naga_oil` renamed and left so.
///
/// It writes a name back only where an item comes with the module, and
/// `use khora::std::camera::*` has none.
fn written_modules(text: &str) -> String {
    // The name of a module is its path in base 32, between a mark and an `X`.
    let renamed = Composer::decorated_name(Some(""), "");
    let mark = &renamed[..renamed.len() - 1];
    let mut parts = text.split(mark);
    let mut written = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let run = part
            .find(|c: char| !c.is_ascii_uppercase() && !c.is_ascii_digit())
            .unwrap_or(part.len());
        // An `X` is a digit of base 32 too: the last one ends the name.
        let end = part[..run].rfind('X');
        match end.and_then(|end| Some((end, from_base32(&part[..end])?))) {
            Some((end, path)) => {
                written.push_str(&path);
                written.push_str("::");
                written.push_str(&part[end + 1..]);
            }
            None => {
                written.push_str(mark);
                written.push_str(part);
            }
        }
    }
    written
}

/// Returns the text `encoded` holds in base 32 (RFC 4648, no padding), or
/// `None` when it holds none.
fn from_base32(encoded: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(encoded.len() * 5 / 8);
    let (mut bits, mut held) = (0_u32, 0);
    for digit in encoded.bytes() {
        let value = match digit {
            b'A'..=b'Z' => digit - b'A',
            b'2'..=b'7' => digit - b'2' + 26,
            _ => return None,
        };
        bits = (bits << 5) | u32::from(value);
        held += 5;
        if held >= 8 {
            held -= 8;
            bytes.push((bits >> held) as u8);
            bits &= (1 << held) - 1;
        }
    }
    String::from_utf8(bytes).ok()
}

/// Returns true if `naga_oil` counts the position of `error` in the source
/// without its WGSL directives, while it shows it in the source with them.
///
/// The preprocessor's errors are so; naga's point into the text it was given.
fn is_placed_without_directives(error: &ComposerErrorInner) -> bool {
    matches!(
        error,
        ComposerErrorInner::ImportParseError(..)
            | ComposerErrorInner::ImportNotFound(..)
            | ComposerErrorInner::NotEnoughEndIfs(..)
            | ComposerErrorInner::TooManyEndIfs(..)
            | ComposerErrorInner::ElseWithoutCondition(..)
            | ComposerErrorInner::DefineInModule(..)
            | ComposerErrorInner::UnknownShaderDef { .. }
            | ComposerErrorInner::UnknownShaderDefOperator { .. }
            | ComposerErrorInner::InvalidShaderDefComparisonValue { .. }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every module name the composer makes is written back as its path, with
    /// what stands around it, whatever the length of the path.
    #[test]
    fn a_renamed_module_is_written_back_as_its_path() {
        let long = "khora::lighting::structs::XX_7é";
        for (end, _) in long.char_indices().skip(1) {
            let path = &long[..end];
            let name = Composer::decorated_name(Some(path), "");
            let text = format!("use {name}*; // {name}{{a}}, {name}");
            assert_eq!(
                written_modules(&text),
                format!("use {path}::*; // {path}::{{a}}, {path}::")
            );
        }
    }

    /// A text holding the composer's mark and no name after it is left as it is.
    #[test]
    fn a_mark_without_a_name_is_left() {
        let renamed = Composer::decorated_name(Some(""), "");
        let mark = &renamed[..renamed.len() - 1];
        for text in ["", "no name", mark, &format!("{mark}1X é{mark}abc")] {
            assert_eq!(written_modules(text), text);
        }
    }
}
