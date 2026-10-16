//! Shared value, host-IO and metering kernel. No AST/IR control dispatch here.
use super::*;
pub(super) struct Core<'a> {
    pub(super) steps: usize,
    pub(super) depth: usize,
    pub(super) output_bytes: usize,
    pub(super) output: Vec<String>,
    pub(super) work: usize,
    pub(super) function_depth: usize,
    pub(super) bootstrap: bool,
    pub(super) host: &'a mut crate::host_io::IoHost,
    pub(super) metrics: crate::execution::Metrics,
}
impl<'host> Core<'host> {
    pub(super) fn new(host: &'host mut crate::host_io::IoHost) -> Self {
        Self {
            steps: STEP_LIMIT,
            depth: 0,
            output_bytes: 0,
            output: Vec::new(),
            work: WORK_LIMIT,
            function_depth: 0,
            bootstrap: false,
            host,
            metrics: crate::execution::Metrics::default(),
        }
    }
    pub(super) fn charge(&mut self, amount: usize, span: Span) -> Result<(), Signal> {
        self.work = self.work.checked_sub(amount).ok_or_else(|| {
            Diagnostic::new(
                "E0313",
                "interpreter value-work budget exceeded (64 MiB)",
                span,
            )
        })?;
        Ok(())
    }
    pub(super) fn validate_value(&self, value: &Value, span: Span) -> Result<(), Signal> {
        if let Value::IrClosure(value) = value
            && value.weight > VALUE_LIMIT
        {
            return Err(Diagnostic::new(
                "E0312",
                "closure exceeds logical weight limit (4 MiB)",
                span,
            )
            .into());
        }
        match &value {
            Value::Closure(value) if value.weight > VALUE_LIMIT => {
                return Err(Diagnostic::new(
                    "E0312",
                    "closure exceeds logical weight limit (4 MiB)",
                    span,
                )
                .into());
            }
            Value::Text(t) if t.len() > OUTPUT_LIMIT => {
                return Err((Diagnostic::new(
                    "E0303",
                    "Text value exceeds prototype limit (1 MiB)",
                    span,
                ))
                .into());
            }
            Value::List { elements, weight }
                if elements.len() > LIST_LIMIT || *weight > VALUE_LIMIT =>
            {
                return Err((Diagnostic::new(
                    "E0312",
                    "List exceeds prototype size limit (65536 elements, 4 MiB logical weight)",
                    span,
                ))
                .into());
            }
            Value::Record(value) if value.weight > VALUE_LIMIT => {
                return Err((Diagnostic::new(
                    "E0312",
                    "Record exceeds logical weight limit (4 MiB)",
                    span,
                ))
                .into());
            }
            Value::Enum(value) if value.weight > VALUE_LIMIT => {
                return Err((Diagnostic::new(
                    "E0312",
                    "Enum exceeds logical weight limit (4 MiB)",
                    span,
                ))
                .into());
            }
            _ => {}
        }
        if value.depth() > VALUE_DEPTH_LIMIT {
            return Err((Diagnostic::new(
                "E0317",
                "value nesting exceeds prototype limit (64)",
                span,
            ))
            .into());
        }
        Ok(())
    }
    pub(super) fn value(&mut self, value: Value, span: Span) -> Result<Value, Signal> {
        self.validate_value(&value, span)?;
        self.charge(value.weight(), span)?;
        Ok(value)
    }
    pub(super) fn copy(&mut self, value: &Value, span: Span) -> Result<Value, Signal> {
        self.charge(value.weight(), span)?;
        Ok(value.clone())
    }
    pub(super) fn list(&mut self, elements: Vec<Value>, span: Span) -> Result<Value, Signal> {
        let weight = elements
            .iter()
            .fold(32usize, |n, v| n.saturating_add(v.weight()));
        self.value(Value::List { elements, weight }, span)
    }
    pub(super) fn record(
        &mut self,
        record: &str,
        values: Vec<(&str, Value)>,
        span: Span,
    ) -> Result<Value, Signal> {
        let weight = values.iter().fold(32 + record.len(), |n, (name, v)| {
            n.saturating_add(name.len()).saturating_add(v.weight())
        });
        if weight > VALUE_LIMIT {
            return Err((Diagnostic::new(
                "E0312",
                "Record exceeds logical weight limit (4 MiB)",
                span,
            ))
            .into());
        }
        self.charge(weight, span)?;
        let value = Value::Record(Box::new(RecordValue {
            type_id: record.to_owned(),
            fields: values
                .into_iter()
                .map(|(name, v)| (name.to_owned(), v))
                .collect(),
            weight,
        }));
        self.validate_value(&value, span)?;
        Ok(value)
    }
    pub(super) fn tick(&mut self, span: Span) -> Result<(), Signal> {
        if self.steps == 0 {
            return Err(
                (Diagnostic::new("E0300", "interpreter step limit reached (10000)", span)).into(),
            );
        }
        self.steps -= 1;
        Ok(())
    }
    pub(super) fn enum_value(
        &mut self,
        enum_name: &str,
        variant: &str,
        values: Vec<(&str, Value)>,
        span: Span,
    ) -> Result<Value, Signal> {
        let weight = values
            .iter()
            .fold(32 + enum_name.len() + variant.len(), |n, (name, v)| {
                n.saturating_add(name.len()).saturating_add(v.weight())
            });
        if weight > VALUE_LIMIT {
            return Err((Diagnostic::new(
                "E0312",
                "Enum exceeds logical weight limit (4 MiB)",
                span,
            ))
            .into());
        }
        self.charge(weight, span)?;
        let value = Value::Enum(Box::new(EnumValue {
            type_id: enum_name.into(),
            variant: variant.into(),
            fields: values
                .into_iter()
                .map(|(name, v)| (name.to_owned(), v))
                .collect(),
            weight,
        }));
        self.validate_value(&value, span)?;
        Ok(value)
    }
    pub(super) fn enter(&mut self, span: Span) -> Result<(), Signal> {
        if self.depth >= DEPTH_LIMIT {
            return Err((Diagnostic::new(
                "E0301",
                "interpreter evaluation depth limit reached (96)",
                span,
            ))
            .into());
        }
        self.depth += 1;
        self.metrics.peak_depth = self.metrics.peak_depth.max(self.depth);
        Ok(())
    }
    pub(super) fn access_field<'a>(
        &mut self,
        base: Access<'a>,
        name: &str,
        span: Span,
    ) -> Result<Access<'a>, Signal> {
        match base {
            Access::Borrowed(value) => Ok(Access::Borrowed(field_element(value, name, span)?)),
            Access::Owned(value) => self
                .copy(field_element(&value, name, span)?, span)
                .map(Access::Owned),
        }
    }
    pub(super) fn access_index<'a>(
        &mut self,
        base: Access<'a>,
        index: &Value,
        span: Span,
    ) -> Result<Access<'a>, Signal> {
        match base {
            Access::Borrowed(v @ Value::List { .. }) => Ok(Access::Borrowed(list_element(
                v,
                index_number(index, span)?,
                span,
            )?)),
            value => self.index(value.value(), index, span).map(Access::Owned),
        }
    }
    pub(super) fn index(
        &mut self,
        collection: &Value,
        index: &Value,
        span: Span,
    ) -> Result<Value, Signal> {
        let at = index_number(index, span)?;
        match collection {
            Value::List { .. } => self.copy(list_element(collection, at, span)?, span),
            Value::Text(text) => {
                self.charge(text.len(), span)?;
                let ch = usize::try_from(at)
                    .ok()
                    .and_then(|at| text.chars().nth(at))
                    .ok_or_else(|| Diagnostic::new("E0310", "Text index is out of bounds", span))?;
                self.value(Value::Text(ch.to_string()), span)
            }
            _ => Err((invariant(span)).into()),
        }
    }
    pub(super) fn length(&mut self, value: &Value, span: Span) -> Result<Value, Signal> {
        let length = match value {
            Value::List { elements, .. } => elements.len(),
            Value::Text(text) => {
                self.charge(text.len(), span)?;
                text.chars().count()
            }
            _ => return Err((invariant(span)).into()),
        };
        self.value(Value::Int(length as i64), span)
    }
    pub(super) fn render_value(&mut self, value: &Value, span: Span) -> Result<String, Signal> {
        let size = display_size(value, false)
            .filter(|n| *n <= OUTPUT_LIMIT)
            .ok_or_else(|| {
                Diagnostic::new(
                    "E0303",
                    "formatted Text exceeds prototype limit (1 MiB)",
                    span,
                )
            })?;
        self.charge(size + 32, span)?;
        let mut output = String::with_capacity(size);
        display(value, false, &mut output);
        Ok(output)
    }
    pub(super) fn intrinsic(
        &mut self,
        intrinsic: Intrinsic,
        mut args: Vec<Value>,
        span: Span,
    ) -> Result<Value, Signal> {
        match intrinsic {
            Intrinsic::ListMap | Intrinsic::ListFilter | Intrinsic::ListFold => {
                Err(invariant(span).into())
            }
            Intrinsic::FsOpenWrite => {
                let (Value::Authority(cap), Value::Text(path)) = (&args[0], &args[1]) else {
                    return Err(invariant(span).into());
                };
                self.charge(path.len(), span)?;
                match self.host.open_write_new(cap, path) {
                    Ok(handle) => {
                        let name = Name {
                            text: "file".into(),
                            span,
                        };
                        let value = self.enum_value(
                            "std:fs#WriteOpenResult",
                            "Opened",
                            vec![(name.text.as_str(), Value::WriteHandle(handle.clone()))],
                            span,
                        );
                        if value.is_err() {
                            self.host.close_write(
                                &handle,
                                crate::host_io::CloseReason::Trap,
                                false,
                            );
                        }
                        value
                    }
                    Err(error) => {
                        let name = Name {
                            text: "error".into(),
                            span,
                        };
                        let value = self.write_failure_value(error, span)?;
                        self.enum_value(
                            "std:fs#WriteOpenResult",
                            "Failed",
                            vec![(name.text.as_str(), value)],
                            span,
                        )
                    }
                }
            }
            Intrinsic::FsWriteText | Intrinsic::FsFinishWrite => {
                let Value::WriteHandle(handle) = &args[0] else {
                    return Err(invariant(span).into());
                };
                let written = if intrinsic == Intrinsic::FsWriteText {
                    let Value::Text(text) = &args[1] else {
                        return Err(invariant(span).into());
                    };
                    self.charge(text.len(), span)?;
                    self.host.write_text(handle, text)
                } else {
                    self.host.finish_write(handle)
                };
                match written {
                    Ok(bytes) => self.standard_result("Ok", Value::Int(bytes as i64), span),
                    Err(error) => {
                        let value = self.write_failure_value(error, span)?;
                        self.standard_result("Err", value, span)
                    }
                }
            }
            Intrinsic::FsOpenRead => {
                let (Value::Authority(cap), Value::Text(path)) = (&args[0], &args[1]) else {
                    return Err(invariant(span).into());
                };
                self.charge(path.len(), span)?;
                match self.host.open_read(cap, path) {
                    Ok(handle) => {
                        let name = Name {
                            text: "file".into(),
                            span,
                        };
                        let value = self.enum_value(
                            "std:fs#ReadOpenResult",
                            "Opened",
                            vec![(name.text.as_str(), Value::ReadHandle(handle.clone()))],
                            span,
                        );
                        if value.is_err() {
                            self.host
                                .close_read(&handle, crate::host_io::CloseReason::Trap);
                        }
                        value
                    }
                    Err(error) => {
                        let name = Name {
                            text: "error".into(),
                            span,
                        };
                        let value = self.io_error_value(error, span)?;
                        self.enum_value(
                            "std:fs#ReadOpenResult",
                            "Failed",
                            vec![(name.text.as_str(), value)],
                            span,
                        )
                    }
                }
            }
            Intrinsic::FsReadLine => {
                let Value::ReadHandle(handle) = &args[0] else {
                    return Err(invariant(span).into());
                };
                match self.host.read_line(handle) {
                    Ok(line) => {
                        let names = ["text", "end"].map(|text| Name {
                            text: text.into(),
                            span,
                        });
                        let declaration = "std:fs#TextLine";
                        let value = self.record(
                            declaration,
                            vec![
                                (names[0].text.as_str(), Value::Text(line.text)),
                                (names[1].text.as_str(), Value::Bool(line.end)),
                            ],
                            span,
                        )?;
                        self.standard_result("Ok", value, span)
                    }
                    Err(error) => {
                        let error = self.io_error_value(error, span)?;
                        self.standard_result("Err", error, span)
                    }
                }
            }
            Intrinsic::FsReadRoot | Intrinsic::FsCreateRoot => {
                if !self.bootstrap {
                    return Err(invariant(span).into());
                }
                let acquired = if intrinsic == Intrinsic::FsReadRoot {
                    self.host.read_authority()
                } else {
                    self.host.create_authority()
                };
                match acquired {
                    Ok(cap) => self.standard_result("Ok", Value::Authority(cap), span),
                    Err(error) => {
                        let error = self.io_error_value(error, span)?;
                        self.standard_result("Err", error, span)
                    }
                }
            }
            Intrinsic::FsReadScope | Intrinsic::FsCreateScope => {
                let (Value::Authority(cap), Value::Text(path)) = (&args[0], &args[1]) else {
                    return Err(invariant(span).into());
                };
                self.charge(path.len(), span)?;
                let narrowed = if intrinsic == Intrinsic::FsReadScope {
                    self.host.narrow_read(cap, path)
                } else {
                    self.host.narrow_create(cap, path)
                };
                match narrowed {
                    Ok(cap) => self.standard_result("Ok", Value::Authority(cap), span),
                    Err(error) => {
                        let error = self.io_error_value(error, span)?;
                        self.standard_result("Err", error, span)
                    }
                }
            }
            Intrinsic::FsReadText => {
                let (Value::Authority(cap), Value::Text(path)) = (&args[0], &args[1]) else {
                    return Err(invariant(span).into());
                };
                self.charge(path.len(), span)?;
                match self.host.read_text_at(cap, path) {
                    Ok(text) => self.standard_result("Ok", Value::Text(text), span),
                    Err(error) => {
                        let error = self.io_error_value(error, span)?;
                        self.standard_result("Err", error, span)
                    }
                }
            }
            Intrinsic::FsWriteTextNew => {
                let (Value::Authority(cap), Value::Text(path), Value::Text(text)) =
                    (&args[0], &args[1], &args[2])
                else {
                    return Err(invariant(span).into());
                };
                self.charge(path.len() + text.len(), span)?;
                match self.host.write_text_new_at(cap, path, text) {
                    Ok(bytes) => self.standard_result("Ok", Value::Int(bytes as i64), span),
                    Err(failure) => {
                        let error = self.io_error_value(failure.error, span)?;
                        let names = ["error", "created", "bytes"].map(|text| Name {
                            text: text.into(),
                            span,
                        });
                        let declaration = "std:fs#WriteError";
                        let value = self.record(
                            declaration,
                            vec![
                                (names[0].text.as_str(), error),
                                (names[1].text.as_str(), Value::Bool(failure.created)),
                                (names[2].text.as_str(), Value::Int(failure.bytes as i64)),
                            ],
                            span,
                        )?;
                        self.standard_result("Err", value, span)
                    }
                }
            }
            Intrinsic::IoRead => {
                let Value::Text(path) = &args[0] else {
                    return Err((invariant(span)).into());
                };
                self.charge(path.len(), span)?;
                let result = self.host.read_text(path);
                match result {
                    Ok(text) => {
                        self.io_variant("ReadResult", "Ok", Some(("text", Value::Text(text))), span)
                    }
                    Err(error) => self.io_failure("ReadResult", error, span),
                }
            }
            Intrinsic::IoWriteNew => {
                let (Value::Text(path), Value::Text(text)) = (&args[0], &args[1]) else {
                    return Err((invariant(span)).into());
                };
                self.charge(path.len() + text.len(), span)?;
                let result = self.host.write_text_new(path, text);
                match result {
                    Ok(bytes) => self.io_variant(
                        "WriteResult",
                        "Ok",
                        Some(("bytes", Value::Int(bytes as i64))),
                        span,
                    ),
                    Err(failure) => self.io_write_failure(failure, span),
                }
            }
            Intrinsic::Print | Intrinsic::ToText => {
                let text = self.render_value(&args[0], span)?;
                if intrinsic == Intrinsic::ToText {
                    return Ok(Value::Text(text));
                }
                self.output_bytes = self.output_bytes.saturating_add(text.len() + 1);
                if self.output_bytes > OUTPUT_LIMIT {
                    return Err((Diagnostic::new(
                        "E0305",
                        "program output exceeds prototype limit (1 MiB)",
                        span,
                    ))
                    .into());
                }
                self.output.push(text);
                self.value(Value::Unit, span)
            }
            Intrinsic::Len => self.length(&args[0], span),
            Intrinsic::Push => {
                let element = args.pop().expect("checked push");
                let Value::List {
                    mut elements,
                    weight,
                } = args.pop().expect("checked push")
                else {
                    return Err((invariant(span)).into());
                };
                if elements.len() >= LIST_LIMIT || weight + element.weight() > VALUE_LIMIT {
                    return Err(
                        (Diagnostic::new("E0312", "push exceeds List size limit", span)).into(),
                    );
                }
                elements.push(element);
                self.list(elements, span)
            }
            Intrinsic::Range => {
                let (Value::Int(start), Value::Int(end)) = (&args[0], &args[1]) else {
                    return Err((invariant(span)).into());
                };
                let count = (*end as i128 - *start as i128).max(0);
                if count > LIST_LIMIT as i128 {
                    return Err((Diagnostic::new(
                        "E0312",
                        "range exceeds List element limit (65536)",
                        span,
                    ))
                    .into());
                }
                let weight = 32 + 32 * count as usize;
                self.charge(weight, span)?;
                let elements = (0..count as i64).map(|i| Value::Int(start + i)).collect();
                Ok(Value::List { elements, weight })
            }
            Intrinsic::Slice => {
                let start = index_number(&args[1], span)?;
                let end = index_number(&args[2], span)?;
                let base = args.remove(0);
                let length = match &base {
                    Value::List { elements, .. } => elements.len(),
                    Value::Text(t) => {
                        self.charge(t.len(), span)?;
                        t.chars().count()
                    }
                    _ => return Err((invariant(span)).into()),
                };
                if start > end || end > length as u64 {
                    return Err((Diagnostic::new(
                        "E0311",
                        "slice requires 0 <= start <= end <= length",
                        span,
                    ))
                    .into());
                }
                let start = usize::try_from(start).expect("bounded slice start");
                let end = usize::try_from(end).expect("bounded slice end");
                match base {
                    Value::List { mut elements, .. } => {
                        self.list(elements.drain(start..end).collect(), span)
                    }
                    Value::Text(t) => {
                        self.charge(t.len() * 2, span)?;
                        let begin = t
                            .char_indices()
                            .map(|(i, _)| i)
                            .chain(std::iter::once(t.len()))
                            .nth(start)
                            .expect("checked text slice");
                        let finish = t
                            .char_indices()
                            .map(|(i, _)| i)
                            .chain(std::iter::once(t.len()))
                            .nth(end)
                            .expect("checked text slice");
                        self.value(Value::Text(t[begin..finish].to_owned()), span)
                    }
                    _ => Err((invariant(span)).into()),
                }
            }
            Intrinsic::Split => {
                let (Value::Text(text), Value::Text(delimiter)) = (&args[0], &args[1]) else {
                    return Err((invariant(span)).into());
                };
                if delimiter.is_empty() {
                    return Err((Diagnostic::new(
                        "E0314",
                        "split delimiter must not be empty",
                        span,
                    ))
                    .into());
                }
                self.charge(text.len() + delimiter.len(), span)?;
                let separators = text.matches(delimiter).take(LIST_LIMIT).count();
                if separators >= LIST_LIMIT {
                    return Err((Diagnostic::new(
                        "E0312",
                        "split exceeds List element limit (65536)",
                        span,
                    ))
                    .into());
                }
                let weight = 32 + 32 * (separators + 1) + text.len() - delimiter.len() * separators;
                if weight > VALUE_LIMIT {
                    return Err((Diagnostic::new(
                        "E0312",
                        "split exceeds List logical weight limit (4 MiB)",
                        span,
                    ))
                    .into());
                }
                self.charge(weight, span)?;
                let elements = text
                    .split(delimiter)
                    .map(|s| Value::Text(s.to_owned()))
                    .collect();
                Ok(Value::List { elements, weight })
            }
            Intrinsic::Join => {
                let (Value::List { elements, .. }, Value::Text(separator)) = (&args[0], &args[1])
                else {
                    return Err((invariant(span)).into());
                };
                let size = elements
                    .iter()
                    .try_fold(0usize, |sum, v| {
                        if let Value::Text(t) = v {
                            sum.checked_add(t.len())
                        } else {
                            None
                        }
                    })
                    .and_then(|n| {
                        separator
                            .len()
                            .checked_mul(elements.len().saturating_sub(1))
                            .and_then(|s| n.checked_add(s))
                    })
                    .filter(|n| *n <= OUTPUT_LIMIT)
                    .ok_or_else(|| {
                        Diagnostic::new(
                            "E0303",
                            "joined Text exceeds prototype limit (1 MiB)",
                            span,
                        )
                    })?;
                self.charge(size + 32, span)?;
                let mut text = String::with_capacity(size);
                for (index, item) in elements.iter().enumerate() {
                    if index != 0 {
                        text.push_str(separator);
                    }
                    let Value::Text(value) = item else {
                        return Err((invariant(span)).into());
                    };
                    text.push_str(value);
                }
                Ok(Value::Text(text))
            }
            Intrinsic::Trim => {
                let Value::Text(t) = &args[0] else {
                    return Err((invariant(span)).into());
                };
                self.charge(t.len(), span)?;
                self.value(Value::Text(t.trim().to_owned()), span)
            }
            Intrinsic::ParseInt => {
                let Value::Text(t) = &args[0] else {
                    return Err((invariant(span)).into());
                };
                self.charge(t.len(), span)?;
                let n = t.parse::<i64>().map_err(|_| {
                    Diagnostic::new(
                        "E0315",
                        "parse_int requires a signed decimal Int without whitespace or overflow",
                        span,
                    )
                })?;
                self.value(Value::Int(n), span)
            }
            Intrinsic::Assert => {
                if args[0] != Value::Bool(true) {
                    return Err((Diagnostic::new("E0316", "assertion failed", span)).into());
                }
                self.value(Value::Unit, span)
            }
        }
    }
    pub(super) fn standard_result(
        &mut self,
        variant: &str,
        value: Value,
        span: Span,
    ) -> Result<Value, Signal> {
        let name = Name {
            text: if variant == "Ok" { "value" } else { "error" }.into(),
            span,
        };
        self.enum_value(
            crate::stdlib::RESULT_RUNTIME_NAME,
            variant,
            vec![(name.text.as_str(), value)],
            span,
        )
    }
    pub(super) fn write_failure_value(
        &mut self,
        failure: crate::host_io::IoWriteFailure,
        span: Span,
    ) -> Result<Value, Signal> {
        let error = self.io_error_value(failure.error, span)?;
        let names = ["error", "created", "bytes"].map(|text| Name {
            text: text.into(),
            span,
        });
        let declaration = "std:fs#WriteError";
        self.record(
            declaration,
            vec![
                (names[0].text.as_str(), error),
                (names[1].text.as_str(), Value::Bool(failure.created)),
                (names[2].text.as_str(), Value::Int(failure.bytes as i64)),
            ],
            span,
        )
    }
    pub(super) fn io_variant(
        &mut self,
        ty: &str,
        variant: &str,
        field: Option<(&str, Value)>,
        span: Span,
    ) -> Result<Value, Signal> {
        let name = Name {
            text: field.as_ref().map_or("", |(n, _)| *n).into(),
            span,
        };
        self.enum_value(
            &format!("{}#{ty}", crate::stdlib::IO_KEY),
            variant,
            field.map_or_else(Vec::new, |(_, value)| vec![(name.text.as_str(), value)]),
            span,
        )
    }
    pub(super) fn io_failure(
        &mut self,
        ty: &str,
        error: crate::host_io::IoError,
        span: Span,
    ) -> Result<Value, Signal> {
        let value = self.io_error_value(error, span)?;
        self.io_variant(ty, "Err", Some(("error", value)), span)
    }
    pub(super) fn io_error_value(
        &mut self,
        error: crate::host_io::IoError,
        span: Span,
    ) -> Result<Value, Signal> {
        let field = if let crate::host_io::IoError::System { code } = error {
            Some(("code", Value::Int(code)))
        } else {
            None
        };
        self.io_variant("Error", error.variant(), field, span)
    }
    pub(super) fn io_write_failure(
        &mut self,
        failure: crate::host_io::IoWriteFailure,
        span: Span,
    ) -> Result<Value, Signal> {
        let error = self.io_error_value(failure.error, span)?;
        let names = ["error", "created", "bytes"].map(|text| Name {
            text: text.into(),
            span,
        });
        self.enum_value(
            &format!("{}#WriteResult", crate::stdlib::IO_KEY),
            "Err",
            vec![
                (names[0].text.as_str(), error),
                (names[1].text.as_str(), Value::Bool(failure.created)),
                (names[2].text.as_str(), Value::Int(failure.bytes as i64)),
            ],
            span,
        )
    }
}
