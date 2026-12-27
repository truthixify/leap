//! Select the pure declaration forms supported by the in-process runtime.
//! Start from Leap's parsed tree, before macro expansion or tactic evaluation.
use super::*;
use crate::name::Names;

pub(super) fn authorize(command: &Stx, names: &Names) -> Result<String> {
    let denied = |reason: &str| Failure(Status::Denied, reason.into(), range(command));
    if !command
        .node_kind()
        .is_some_and(|n| names.display(n) == "Lean.Parser.Command.declaration")
    {
        return Err(denied("only declarations are enabled"));
    }
    let [mods, body] = command.args() else {
        return Err(denied("unknown declaration layout"));
    };
    if mods
        .args()
        .iter()
        .any(|a| !a.args().is_empty() || range(a).is_some())
    {
        return Err(denied("declaration modifiers require host support"));
    }
    let kind = body
        .node_kind()
        .map(|n| names.display(n))
        .unwrap_or_default();
    if !matches!(
        kind.as_str(),
        "Lean.Parser.Command.theorem"
            | "Lean.Parser.Command.definition"
            | "Lean.Parser.Command.axiom"
    ) {
        return Err(denied("unsupported declaration form"));
    }
    let mut work = vec![(body, 0)];
    let mut visited = 0;
    while let Some((s, d)) = work.pop() {
        visited += 1;
        if d > 128 || visited > 8192 {
            return Err(fail(Status::Limit, "syntax tree limit"));
        }
        if visited % 64 == 0 {
            poll()?;
        }
        let Stx::Node(_, k, children) = s else {
            continue;
        };
        let kind = names.display(*k);
        let k = kind.as_str();
        if matches!(
            k,
            "Lean.Parser.Term.sorry"
                | "Lean.Parser.Tactic.tacticSorry"
                | "Lean.Parser.Tactic.tacticAdmit"
        ) {
            return Err(Failure(
                Status::Incomplete,
                "unfinished proof".into(),
                range(s),
            ));
        }
        let supported = match k {
            "null"
            | "num"
            | "hygieneInfo"
            | "Lean.cdot"
            | "Lean.cdotTk"
            | "Lean.Parser.Termination.suffix" => true,
            "term_∧_"
            | "term_∨_"
            | "term_↔_"
            | "term_≤_"
            | "term_≥_"
            | "term_+_"
            | "term_*_"
            | "term_-_"
            | "term_=_"
            | "term_<_"
            | "term_>_"
            | "term_≠_"
            | "Lean.binderIdent"
            | "Lean.bracketedExplicitBinders"
            | "Lean.calcFirstStep"
            | "Lean.calcStep"
            | "Lean.calcSteps"
            | "Lean.calcTactic"
            | "Lean.explicitBinders"
            | "Lean.unbracketedExplicitBinders"
            | "group"
            | "tacticBy_cases_:_"
            | "term-_"
            | "termIfThenElse"
            | "term_%_"
            | "term_/_"
            | "term_^_"
            | "term¬_"
            | "term∃_,_"
            | "termExists_,_" => true,
            _ if k.starts_with("Lean.Parser.Command.") => matches!(
                &k[20..],
                "theorem"
                    | "definition"
                    | "axiom"
                    | "declId"
                    | "declSig"
                    | "optDeclSig"
                    | "declValSimple"
            ),
            _ if k.starts_with("Lean.Parser.Term.") => matches!(
                &k[17..],
                "typeSpec"
                    | "explicitBinder"
                    | "implicitBinder"
                    | "strictImplicitBinder"
                    | "instBinder"
                    | "prop"
                    | "type"
                    | "sort"
                    | "anonymousCtor"
                    | "byTactic"
                    | "hole"
                    | "app"
                    | "hygienicLParen"
                    | "paren"
                    | "fun"
                    | "forall"
                    | "arrow"
                    | "explicit"
                    | "namedArgument"
                    | "proj"
                    | "typeAscription"
                    | "show"
                    | "basicFun"
                    | "fromTerm"
                    | "have"
                    | "let"
                    | "letConfig"
                    | "letDecl"
                    | "letId"
                    | "letIdDecl"
                    | "match"
                    | "matchAlt"
                    | "matchAlts"
                    | "matchDiscr"
                    | "sufficesDecl"
                    | "syntheticHole"
            ),
            _ if k.starts_with("Lean.Parser.Tactic.") => matches!(
                &k[19..],
                "tacticSeq"
                    | "tacticSeq1Indented"
                    | "tacticSeqBracketed"
                    | "exact"
                    | "constructor"
                    | "tacticRfl"
                    | "assumption"
                    | "intro"
                    | "apply"
                    | "optConfig"
                    | "cases"
                    | "change"
                    | "contradiction"
                    | "decide"
                    | "dsimp"
                    | "elimTarget"
                    | "induction"
                    | "inductionAlt"
                    | "inductionAltLHS"
                    | "inductionAlts"
                    | "left"
                    | "location"
                    | "locationHyp"
                    | "match"
                    | "omega"
                    | "rcases"
                    | "rcasesPat.ignore"
                    | "rcasesPat.one"
                    | "rcasesPat.tuple"
                    | "rcasesPatLo"
                    | "rcasesPatMed"
                    | "refine"
                    | "right"
                    | "rwRule"
                    | "rwRuleSeq"
                    | "rwSeq"
                    | "simp"
                    | "simpLemma"
                    | "simpa"
                    | "simpaArgsRest"
                    | "split"
                    | "subst"
                    | "tacticHave__"
                    | "tacticLet__"
                    | "tacticSuffices_"
                    | "tacticTrivial"
            ),
            _ => false,
        };
        if !supported {
            return Err(Failure(
                Status::Unsupported,
                format!("unavailable syntax: {k}"),
                range(s),
            ));
        }
        work.extend(children.iter().rev().map(|c| (c, d + 1)));
    }
    let Some(Stx::Ident(_, _, n, _)) = body.args().get(1).and_then(|decl| decl.args().first())
    else {
        return Err(denied("name the declaration explicitly"));
    };
    plain_name(names, *n)
}

/// The tactic reporter sometimes points at the keyword for a term mismatch.
pub(super) fn operand(s: &Stx, names: &Names, span: &Range<usize>) -> Option<Range<usize>> {
    if let Stx::Node(_, kind, children) = s {
        if let [keyword, value] = children.as_ref()
            && range(keyword).as_ref() == Some(span)
            && names.display(*kind) == "Lean.Parser.Tactic.exact"
        {
            return range(value);
        }
        return children.iter().find_map(|c| operand(c, names, span));
    }
    None
}

/// This first interface uses dotted strings. Do not collapse a quoted name
/// containing a dot, a numerical component or an empty component into another.
pub(super) fn plain_name(names: &Names, n: crate::name::Name) -> Result<String> {
    use crate::name::Part;
    if n.is_anon()
        || names.parts(n).iter().any(|p| match p {
            Part::Str(sym) => {
                let s = names.sym_str(*sym);
                s.is_empty()
                    || s.chars().next().is_some_and(|c| c.is_ascii_digit())
                    || !s
                        .chars()
                        .all(|c| c.is_alphanumeric() || c == '_' || c == '\'')
            }
            Part::Num(_) => true,
        })
    {
        return Err(fail(
            Status::Unsupported,
            "name cannot be represented by the dotted identifier API",
        ));
    }
    Ok(names.display(n))
}

pub(super) fn header(s: &Stx, names: &Names) -> Result<()> {
    for import in s.args().get(2).map(Stx::args).unwrap_or_default() {
        for child in import.args() {
            match child {
                Stx::Ident(_, _, n, _) => {
                    plain_name(names, *n)?;
                }
                Stx::Atom(_, a) if a.as_ref() == "import" => {}
                Stx::Node(_, _, args) if args.is_empty() => {}
                _ => {
                    return Err(Failure(
                        Status::Denied,
                        "import modifiers are unavailable".into(),
                        range(child),
                    ));
                }
            }
        }
    }
    Ok(())
}
