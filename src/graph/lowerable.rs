//! Which call expressions the lowered tier (`eval/lowered.rs`) may evaluate in one transition.
//! A pure function of the source graph: scalars, parameter reads, pure builtins, `if`, and calls
//! of top-level unannotated functions whose bodies are themselves such expressions. Values
//! decide the rest at run time, where the tier abandons the region before changing any state.
use super::{Site};
use super::syntax::{Syntax};
use crate::model::{Graph, NodeId};
use crate::builtins::{Evaluation, Form};
use std::collections::HashSet;

impl Graph {
    pub(crate) fn lowerable(&self, call: NodeId) -> bool {
        self.lowerable_cached(call, || self.expression_lowerable(call, &mut HashSet::new()))
    }

    /// `functions` holds the functions under inspection: a recursive call assumes its own
    /// function qualifies, and any failure fails the whole query.
    fn expression_lowerable(&self, id: NodeId, functions: &mut HashSet<NodeId>) -> bool {
        match self.syntax(id) {
            Syntax::Scalar(_) => true,
            Syntax::Reference(name) => {
                !name.contains('.') && matches!(self.lexical_site(id, name), Some(Site::Parameter(..)))
            }
            Syntax::Call(items) => {
                let operands = &items[1..];
                if let Some(descriptor) = self.builtin_call(id) {
                    let admitted = match descriptor.evaluation {
                        Evaluation::Number | Evaluation::Equal | Evaluation::NotEqual | Evaluation::Not => {
                            descriptor.misfit(operands.len()).is_none()
                        }
                        Evaluation::Form(Form::If) => operands.len() == 3,
                        _ => false,
                    };
                    return admitted && operands.iter().all(|&item| self.expression_lowerable(item, functions));
                }
                let Some(name) = self.identifier(items[0]).filter(|name| !name.contains('.')) else {
                    return false;
                };
                let Some(Site::Entry(function)) = self.lexical_site(id, name) else { return false };
                operands.iter().all(|&item| self.expression_lowerable(item, functions))
                    && self.function_lowerable(function, operands.len(), functions)
            }
            _ => false,
        }
    }

    fn function_lowerable(&self, function: NodeId, arity: usize, functions: &mut HashSet<NodeId>) -> bool {
        let Some(items) = self.call(function).filter(|items| items.len() == 3) else { return false };
        let declared = self.params(function).is_ok_and(|params| {
            params.len() == arity && params.iter().all(|(_, annotation)| annotation.is_none())
        });
        self.form(function) == Some("fn")
            && self.enclosing_functions(function).is_empty()
            && declared
            && (!functions.insert(function) || self.expression_lowerable(items[2], functions))
    }
}
