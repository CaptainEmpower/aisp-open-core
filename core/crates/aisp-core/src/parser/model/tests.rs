use super::*;
use LogicalExpression as E;
use TypeExpression as T;

/// `expression` written out with every bracket, so that a test shows the tree.
fn show(e: &E) -> String {
    let all = |items: &[E]| items.iter().map(show).collect::<Vec<_>>().join(",");
    match e {
        E::Variable(name) => name.clone(),
        E::Constant(ConstantValue::Number(n)) => n.to_string(),
        E::Constant(ConstantValue::String(s)) => format!("\"{s}\""),
        E::Constant(ConstantValue::Boolean(b)) => b.to_string(),
        E::Binary { op, left, right } => format!("{op:?}({},{})", show(left), show(right)),
        E::Unary { op, operand } => format!("{op:?}({})", show(operand)),
        E::Temporal { op, operand } => format!("{op:?}({})", show(operand)),
        E::Membership { element, set } => format!("In({},{})", show(element), show(set)),
        E::Application {
            function,
            arguments,
        } => format!("{}[{}]", show(function), all(arguments)),
        E::Quantified { quantifier, body } => {
            let domain = quantifier.domain.as_deref().unwrap_or("?");
            let (kind, name) = (&quantifier.kind, &quantifier.variable);
            format!("{kind:?}({name}:{domain},{})", show(body))
        }
        E::Lambda(lambda) => format!("λ{}.({})", parameters(lambda), show(&lambda.body)),
        E::Conditional {
            condition,
            then,
            otherwise,
        } => format!("If({},{},{})", show(condition), show(then), show(otherwise)),
        E::Case(branches) => {
            let shown = branches.iter().map(|(c, v)| show(c) + ":" + &show(v));
            format!("Case({})", shown.collect::<Vec<_>>().join(","))
        }
        E::Field { record, field } => format!("{}.{field}", show(record)),
        E::Index {
            collection,
            indexes,
        } => format!("At({},{})", show(collection), all(indexes)),
        E::Tuple(items) => format!("Tuple({})", all(items)),
        E::List(items) => format!("List({})", all(items)),
        E::Set(items) => format!("Set({})", all(items)),
        E::Comprehension { element, condition } => {
            format!("Where({},{})", show(element), show(condition))
        }
        E::Raw(text) => format!("Raw({text})"),
    }
}

fn parameters(lambda: &LambdaExpression) -> String {
    let names: Vec<_> = lambda.parameters.iter().map(|p| p.name.as_str()).collect();
    names.join(",")
}

#[track_caller]
fn reads(text: &str, tree: &str) {
    let e = expression(text).unwrap_or_else(|| panic!("not modelled: {text}"));
    assert_eq!(show(&e), tree, "{text}");
}

#[test]
fn operators_bind_as_the_specification_says() {
    for (text, tree) in [
        ("a∧b∨c", "Or(And(a,b),c)"),
        ("a∨b∧c", "Or(a,And(b,c))"),
        ("a⇒b⇒c", "Implication(a,Implication(b,c))"),
        ("a∧b⇔c", "Biconditional(And(a,b),c)"),
        ("a⇔(b⇒c)", "Biconditional(a,Implication(b,c))"),
        ("¬a≡b", "Not(Equivalence(a,b))"),
        ("a≡¬b∧c", "And(Equivalence(a,Not(b)),c)"),
        ("□a∧b", "And(Always(a),b)"),
        ("a-b-c", "Subtract(Subtract(a,b),c)"),
        ("a+b*c<d", "LessThan(Add(a,Multiply(b,c)),d)"),
        ("a/b/c", "Divide(Divide(a,b),c)"),
        ("a·f∘g", "Multiply(a,Compose(f,g))"),
        ("-x^2", "Negate(Power(x,2))"),
        ("a^b^c", "Power(a,Power(b,c))"),
        ("2*-x", "Multiply(2,Negate(x))"),
        ("a⊇b", "Subset(b,a)"),
        ("x∉S", "Not(In(x,S))"),
        ("h⊕l⊕s", "DirectSum(DirectSum(h,l),s)"),
    ] {
        reads(text, tree);
    }
}

#[test]
fn operands_have_a_structure() {
    for (text, tree) in [
        ("m(f)(n(f)(x))", "m[f][n[f][x]]"),
        ("s.layer.ok(x)", "s.layer.ok[x]"),
        ("b[i]+m[i,j]", "Add(At(b,i),At(m,i,j))"),
        ("|x|-‖v‖", "Subtract(Size(x),Norm(v))"),
        ("|1-(|x|)|", "Size(Subtract(1,Size(x)))"),
        ("x²+(0.98)ⁿ", "Add(Power(x,2),Power(0.98,n))"),
        ("⟨a,b⟩≡(c,d)", "Equivalence(Tuple(a,b),Tuple(c,d))"),
        ("[1,2]", "List(1,2)"),
        ("∅≡{}", "Equivalence(Set(),Set())"),
        ("{a,b}∪{⊤}", "Union(Set(a,b),Set(true))"),
        ("𝒫(S)", "PowerSet(S)"),
        ("|{x∈S|p∧q}|", "Size(Where(In(x,S),And(p,q)))"),
        ("if x>0 then x else -x", "If(GreaterThan(x,0),x,Negate(x))"),
        ("case[a≡1→x,_→y]", "Case(Equivalence(a,1):x,_:y)"),
        ("λx.λ(y,z:ℕ).x", "λx.(λy,z.(x))"),
        ("f()", "f[]"),
        ("\"a b\"", "\"a b\""),
    ] {
        reads(text, tree);
    }
}

#[test]
fn quantifiers_bind_each_name_and_reach_to_the_end() {
    for (text, tree) in [
        ("∀x∈T:x≥0", "Universal(x:T,GreaterEqual(x,0))"),
        (
            "∀a,b∈T,c∈𝒫(U):d∧e",
            "Universal(a:T,Universal(b:T,Universal(c:𝒫(U),And(d,e))))",
        ),
        ("∀x:T→p", "Universal(x:T,p)"),
        ("∀u:User,r:Res.p", "Universal(u:User,Universal(r:Res,p))"),
        ("∀F:Functor,g.p", "Universal(F:Functor,Universal(g:?,p))"),
        ("∀x:P(x)→q", "Universal(x:?,Implication(P[x],q))"),
        ("∀x.p", "Universal(x:?,p)"),
        ("∃!x:p", "UniqueExistential(x:?,p)"),
        ("∀b∈dom(R):p", "Universal(b:dom(R),p)"),
        ("a∧∃x∈T:b∨c", "And(a,Existential(x:T,Or(b,c)))"),
    ] {
        reads(text, tree);
    }
}

#[test]
fn what_has_no_single_reading_is_left_out() {
    for text in [
        "a<b<c",
        "a⇒b⇔c",
        "a⇒b⇔(c)",
        "a⇔b⇒c",
        "a⇔b⇔c",
        "a∪b∩c",
        "a⊕b+c",
        "f x",
        "r{role:=x}",
        "[x|xs]",
        "x'(y)'",
        "90d",
        "λ(x,x).x",
        "λ(x,).x",
        "∀x,x∈T:p",
        "a≜b",
        "⊢a",
        "a b",
        "",
    ] {
        assert_eq!(expression(text), None, "{text}");
    }
}

#[test]
fn deep_and_long_input_is_left_out() {
    for text in [
        "(".repeat(5_000) + "x" + &")".repeat(5_000),
        "¬".repeat(5_000) + "x",
        "-".repeat(5_000) + "x",
        "x".to_string() + &"+x".repeat(5_000),
        "x".to_string() + &"⇒x".repeat(5_000),
        "x".to_string() + &"^x".repeat(5_000),
        "f".to_string() + &"(x)".repeat(5_000),
        "λx.".repeat(5_000) + "x",
        "∀x∈{".repeat(5_000),
        "∀x:T.".repeat(5_000) + "x",
    ] {
        assert_eq!(expression(&text), None);
    }
    let names: Vec<_> = (0..5_000).map(|i| format!("x{i}")).collect();
    assert_eq!(expression(&format!("∀{}∈T:p", names.join(","))), None);
    // Each of these has two readings to try at every level.
    for level in [
        "𝒫(",
        "{a:𝒫(",
        "{a:F⟨",
        "{a:T|{a:",
        "{a:T|∀x:",
        "{a:T|λx:",
        "(",
        "()→(",
    ] {
        let nested = "T≜".to_string() + &level.repeat(5_000);
        assert_eq!(type_definition(&nested), None);
        assert_eq!(rule(&nested), None);
    }
    for level in [
        "∀x∈{y:T|",
        "∀x:{y:T|",
        "∀x:(a,",
        "∀x∈𝒫({y:T|",
        "|{x|",
        "case[a→",
    ] {
        assert_eq!(expression(&level.repeat(5_000)), None);
    }
}

#[track_caller]
fn reads_type(text: &str, expected: T) {
    let statement = format!("X≜{text}");
    assert_eq!(
        type_definition(&statement),
        Some(("X".to_string(), expected)),
        "{text}"
    );
}

#[test]
fn types_have_a_structure() {
    let basic = T::Basic;
    let custom = |name: &str| T::Basic(BasicType::Custom(name.to_string()));
    let (nat, string) = (|| basic(BasicType::Natural), || basic(BasicType::String));
    let function = |params, return_type| T::Function {
        params,
        return_type: Box::new(return_type),
    };
    reads_type("ℂ", basic(BasicType::Complex));
    reads_type("ℚ", basic(BasicType::Rational));
    reads_type("Money", custom("Money"));
    reads_type("ℝ⁷⁶⁸", basic(BasicType::VectorSpace(768)));
    reads_type("ℝ^512", basic(BasicType::VectorSpace(512)));
    reads_type("768", T::Constant(768.0));
    reads_type(
        "{x:ℕ|p}",
        T::Refinement {
            variable: "x".to_string(),
            base: Box::new(nat()),
            condition: Box::new(E::Variable("p".to_string())),
        },
    );
    reads_type("ℝⁿ", basic(BasicType::RealVector));
    reads_type(
        "⟨id:ℕ,tags:𝒫(𝕊)⟩",
        T::Record(vec![
            ("id".to_string(), nat()),
            ("tags".to_string(), T::Set(Box::new(string()))),
        ]),
    );
    reads_type("⟨ℕ,𝕊⟩", T::Tuple(vec![nat(), string()]));
    reads_type("(ℕ,𝕊)", T::Tuple(vec![nat(), string()]));
    reads_type("ℕ×𝕊", T::Product(vec![nat(), string()]));
    reads_type("ℕ|𝕊", T::Union(vec![nat(), string()]));
    reads_type("A⊕B", T::DirectSum(vec![custom("A"), custom("B")]));
    reads_type("ℕ→𝕊", function(vec![nat()], string()));
    reads_type("(ℕ,𝕊)→ℕ", function(vec![nat(), string()], nat()));
    reads_type("()→ℕ", function(vec![], nat()));
    reads_type(
        "ℕ→ℕ→𝕊",
        function(vec![nat()], function(vec![nat()], string())),
    );
    reads_type("{ℕ}", T::Set(Box::new(nat())));
    reads_type(
        "{a,\"b c\",⊕}",
        T::Enumeration(vec!["a".into(), "\"b c\"".into(), "⊕".into()]),
    );
    reads_type(
        "Natural[10]",
        T::Array {
            element: Box::new(nat()),
            size: 10,
        },
    );
    let list = T::Generic {
        name: "List".to_string(),
        arguments: vec![nat()],
    };
    reads_type("[ℕ]", list.clone());
    reads_type("List⟨ℕ⟩", list);
}

#[test]
fn types_with_conditions_are_left_out() {
    for text in [
        "ℝ⁺",
        "𝔹⁸",
        "ℝ⁰",
        "ℝ²:safety", // nothing checks what the label says
        "ℝ^0.5",
        "ℝ[0,1]",
        "ℕ∈[0,8]",
        "{x:ℕ|x>0,y}",
        "⟨a:ℕ,a:𝕊⟩",
        "⟨a:ℕ,𝕊⟩",
        "Won(Player)",
        "T?",
        "()",
        "ℕ ∧ 1=2",
        "\"text\"",
    ] {
        assert_eq!(type_definition(&format!("X≜{text}")), None, "{text}");
    }
    assert_eq!(type_definition("X:Type≜ℕ"), None);
    assert_eq!(type_definition("ℕ"), None);
}

#[test]
fn functions_keep_their_parameters_and_body() {
    let (name, lambda) = function_definition("add≜λ(a:ℕ,b).a+b").unwrap();
    assert_eq!((name.as_str(), parameters(&lambda)), ("add", "a,b".into()));
    let first = &lambda.parameters[0].param_type;
    assert_eq!(first, &Some(T::Basic(BasicType::Natural)));
    assert_eq!(lambda.parameters[1].param_type, None);
    assert_eq!(show(&lambda.body), "Add(a,b)");

    for (text, names) in [("λx y.x", "x,y"), ("λx,y:V.x", "x,y"), ("λ.x", "")] {
        let (_, lambda) = function_definition(&format!("f≜{text}")).unwrap();
        assert_eq!(parameters(&lambda), names, "{text}");
        assert_eq!(show(&lambda.body), "x");
    }
    let (_, alias) = function_definition("f≜g").unwrap();
    assert_eq!((alias.parameters.len(), show(&alias.body)), (0, "g".into()));

    // Text, or a claim, is not a function.
    for text in ["f≜\"proven\"", "f≜λx", "f≜λx.x ⊢x", "f≜1=2", "f(x)≜x"] {
        assert_eq!(function_definition(text), None, "{text}");
    }
}

#[test]
fn a_rule_keeps_its_first_quantifier_apart() {
    let model = rule("∀x,y∈T:x≡y").unwrap();
    let quantifier = model.quantifier.unwrap();
    assert_eq!(quantifier.variable, "x");
    assert_eq!(quantifier.domain.as_deref(), Some("T"));
    let inner = "Universal(y:T,Equivalence(x,y))";
    assert_eq!(show(&model.expression), inner);
    assert_eq!(model.raw_text, "∀x,y∈T:x≡y");

    let model = rule("limit≜a∧b").unwrap();
    assert_eq!(show(&model.expression), "Definition(limit,And(a,b))");
    assert!(model.quantifier.is_none());
}
