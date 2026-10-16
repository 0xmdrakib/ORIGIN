//! Private native list contracts retain rigid source wrapper signatures.
use super::*;

impl Checker<'_> {
    pub(super) fn list_intrinsic(
        &mut self,
        intrinsic: Intrinsic,
        args: &[Expr],
        span: Span,
        locals: &Bindings,
        owner: &str,
    ) -> Result<Type, Diagnostic> {
        let input = self.expression(&args[0], locals, owner)?;
        let Type::List(element) = &input else {
            return Err(Diagnostic::new(
                "E0215",
                "native list operation expects a List",
                args[0].span,
            ));
        };
        let initial = if intrinsic == Intrinsic::ListFold {
            Some(self.expression(&args[1], locals, owner)?)
        } else {
            None
        };
        let callback = if initial.is_some() { 2 } else { 1 };
        let ExprKind::Name { name } = &args[callback].kind else {
            return Err(Diagnostic::new(
                "E0295",
                "private native callback requires a named callable binding",
                args[callback].span,
            ));
        };
        let saved = self.callback_argument.replace(name.span);
        let checked = self.expression(&args[callback], locals, owner);
        self.callback_argument = saved;
        let actual = checked?;
        let Type::Function { result, .. } = &actual else {
            return Err(Diagnostic::new(
                "E0291",
                "native callback value is not callable",
                args[callback].span,
            ));
        };
        let expected_result = match intrinsic {
            Intrinsic::ListFilter => Type::Bool,
            Intrinsic::ListFold => initial.clone().expect("fold initial type"),
            Intrinsic::ListMap => (**result).clone(),
            _ => unreachable!(),
        };
        let mut parameters = Vec::new();
        if let Some(initial) = &initial {
            parameters.push(initial.clone());
        }
        parameters.push((**element).clone());
        self.require(
            Type::Function {
                parameters,
                result: Box::new(expected_result),
            },
            actual.clone(),
            args[callback].span,
        )?;
        Ok(match intrinsic {
            Intrinsic::ListMap => Type::List(result.clone()),
            Intrinsic::ListFilter => input,
            Intrinsic::ListFold => initial.expect("fold initial type"),
            _ => {
                return Err(Diagnostic::new(
                    "E0399",
                    "unknown native list operation",
                    span,
                ));
            }
        })
    }
}
