# CWE Pattern Formal Specifications

## Overview

`tests/fixtures/security/cwe_patterns.aisp` specifies the safety properties behind five
common vulnerabilities in AISP (AI Specification Protocol). The properties do not depend on
a programming language and can serve as a reference for design and code review.

- **They are not proved.** `aisp-cli` checks the form and types of the specification. The
  solver cannot decide its rules, so it has no formal verdict.
- **They are not a scanner.** Nothing in this repository checks source code against them or
  connects them to analysis tools.

## Patterns

| CWE | Vulnerability | Rule | What it requires |
|-----|---------------|------|------------------|
| [CWE-119](https://cwe.mitre.org/data/definitions/119.html) | Buffer overflow | `BoundsSafe` | An access stays within the capacity of its buffer |
| [CWE-89](https://cwe.mitre.org/data/definitions/89.html) | SQL injection | `SQLSafe` | A query is parameterized, or all its parameters are sanitized |
| [CWE-362](https://cwe.mitre.org/data/definitions/362.html) | Race condition (TOCTOU) | `TOCTOUSafe` | A resource is used soon after it was checked, and not modified in between |
| [CWE-190](https://cwe.mitre.org/data/definitions/190.html) | Integer overflow | `OverflowSafe` | A result stays within the bounds of its type |
| [CWE-416](https://cwe.mitre.org/data/definitions/416.html) | Use after free | `UAFSafe` | Memory is accessed only while it is allocated |

The specification also has safe versions of the operations, such as `SafeCopy` and
`BuildQuery`, and temporal properties and invariants.

## Examples

These show what the rules mean in real code. No tool here checks them.

```c
// CWE-119
char buffer[256];
strcpy(buffer, user_input);  // violates BoundsSafe if the input is too long

if (strlen(user_input) < sizeof(buffer)) {
    strcpy(buffer, user_input);  // stays within the buffer
}
```

```java
// CWE-89
String query = "SELECT * FROM users WHERE id = " + userId;  // violates SQLSafe

PreparedStatement stmt = conn.prepareStatement("SELECT * FROM users WHERE id = ?");
stmt.setString(1, userId);  // parameterized
```

```rust
// CWE-416: the Rust compiler rejects this
let ptr = Box::new(42);
drop(ptr);
println!("{}", *ptr);
```

## Validating the specification

```bash
cargo build --release --locked -p aisp-cli
./target/release/aisp-cli tests/fixtures/security/cwe_patterns.aisp
```

This checks form and types. `-l formal` rejects the file, because the solver cannot decide
its rules and does not check the claims in its other blocks.

To add a pattern, define its types in `⟦Σ:Types⟧` and its rule in `⟦Γ:Rules⟧`, then validate
the file again.
