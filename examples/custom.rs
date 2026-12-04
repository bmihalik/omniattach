// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Example: registers your own in-process converter as a facade route. Usage: `custom
//! INPUT.txt`.

use omniattach::*;
use serde_json::json;

/// Registers a text-reading closure as the route `my-documents` and converts the input with it.
fn main() -> Result<()> {
    let path = std::env::args()
        .nth(1)
        .ok_or_else(|| Error::Configuration("usage: custom INPUT.txt".into()))?;
    // Any `Fn(&StagedInput, &ConversionRequest, &JobContext) -> Result<ConversionData>` is a
    // converter; implement `Converter` on a type for larger ones.
    let converter = |input: &StagedInput, _: &ConversionRequest, job: &JobContext| {
        job.check()?;
        let text = std::fs::read_to_string(&input.path)?;
        let mut data = ConversionData::default().payload(
            "example/source-text",
            json!({"chars": text.chars().count()}),
        )?;
        data.text.push(TextFragment {
            text,
            location: json!({"kind": "whole_source"}),
        });
        Ok(data)
    };
    let engine = OmniAttach::builder()
        .register(
            Route::new(
                "my-documents",
                vec![Format::Text],
                vec![Goal::Extract],
                ExecutionKind::InProcess,
            ),
            converter,
        )
        .build()?;
    let result = engine.convert(
        &ConversionRequest::new(path, Goal::Extract).with_route("my-documents"),
        &Context::default(),
    )?;
    println!("{}", result.manifest().to_json()?);
    Ok(())
}
