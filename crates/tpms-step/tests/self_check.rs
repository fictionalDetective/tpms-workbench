// SPDX-License-Identifier: Apache-2.0

//! N7 self-check parser tests: valid syntax/counts and typed error locations.

use std::error::Error;

use tpms_step::{SelfCheckReport, StepError, self_check};

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

fn valid_file(body: &str) -> String {
    format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('x'),'2;1');\nENDSEC;\nDATA;\n{body}ENDSEC;\nEND-ISO-10303-21;\n"
    )
}

fn expect_error(text: &str) -> Result<StepError, Box<dyn Error>> {
    match self_check(text) {
        Ok(report) => Err(format!("expected failure, got {report:?}").into()),
        Err(error) => Ok(error),
    }
}

#[test]
fn minimal_file_passes_with_exact_counts() -> TestResult {
    let body = concat!(
        "#1=CARTESIAN_POINT('',(1.0,2.,-3.0E-2));\n",
        "#2=VERTEX_POINT('',#1);\n",
        "#3=ODD($,*,.UNSPECIFIED.,(),'it''s');\n",
    );
    let text = valid_file(body);
    assert_eq!(
        self_check(&text)?,
        SelfCheckReport {
            header_entities: 1,
            data_entities: 3,
            references: 1,
            reals: 3,
        }
    );
    Ok(())
}

#[test]
fn forward_references_resolve_and_header_references_are_checked() -> TestResult {
    let text = valid_file("#1=VERTEX_POINT('',#2);\n#2=CARTESIAN_POINT('',(0.0,0.0,0.0));\n");
    let report = self_check(&text)?;
    assert_eq!(report.data_entities, 2);
    assert_eq!(report.references, 1);
    assert_eq!(report.reals, 3);

    let header_ref = concat!(
        "ISO-10303-21;\n",
        "HEADER;\n",
        "FILE_NAME('a','b',('c'),('d'),'e','f','');\n",
        "FILE_DESCRIPTION((#1),'2;1');\n",
        "ENDSEC;\n",
        "DATA;\n",
        "ENDSEC;\n",
        "END-ISO-10303-21;\n",
    );
    let error = expect_error(header_ref)?;
    assert!(
        matches!(error, StepError::UnresolvedReference { id: 1, line: 4, .. }),
        "unexpected error: {error:?}"
    );
    Ok(())
}

#[test]
fn unresolved_reference_reports_its_location() -> TestResult {
    let text = valid_file("#1=VERTEX_POINT('',#7);\n");
    let error = expect_error(&text)?;
    let column = "#1=VERTEX_POINT('',#7);"
        .find("#7")
        .map_or(0, |index| index + 1);
    assert!(
        matches!(
            error,
            StepError::UnresolvedReference { id: 7, line: 6, column: found } if found == column
        ),
        "unexpected error: {error:?}"
    );
    assert_eq!(column, 20);
    Ok(())
}

#[test]
fn invalid_and_duplicate_entity_ids_are_typed() -> TestResult {
    assert_eq!(
        expect_error(&valid_file("#1=POINT();\n#1=AGAIN();\n"))?,
        StepError::DuplicateEntityId {
            id: 1,
            first_line: 6,
            line: 7,
        }
    );
    for (body, expected_text) in [
        ("#0=POINT();\n", "0"),
        ("#=POINT();\n", ""),
        ("#99999999999=POINT();\n", "99999999999"),
    ] {
        let error = expect_error(&valid_file(body))?;
        assert!(
            matches!(
                &error,
                StepError::InvalidEntityId { line: 6, text, .. } if text == expected_text
            ),
            "unexpected error for {body:?}: {error:?}"
        );
    }
    Ok(())
}

#[test]
fn malformed_numbers_and_missing_decimal_points_are_typed() -> TestResult {
    for text in ["1E-3", "1e-3"] {
        let error = expect_error(&valid_file(&format!("#1=X({text});\n")))?;
        assert!(
            matches!(
                &error,
                StepError::RealMissingDecimalPoint { line: 6, text: found, .. } if found == text
            ),
            "unexpected error for {text}: {error:?}"
        );
    }
    for token in ["1.0E999", "1.2.3", "--1", "1.0+2", "-"] {
        let error = expect_error(&valid_file(&format!("#1=X({token});\n")))?;
        assert!(
            matches!(error, StepError::InvalidNumber { line: 6, .. }),
            "unexpected error for {token}: {error:?}"
        );
    }
    let report = self_check(&valid_file("#1=X(12,-7);\n"))?;
    assert_eq!(report.reals, 0);
    assert_eq!(report.data_entities, 1);
    Ok(())
}

#[test]
fn string_and_syntax_errors_carry_positions() -> TestResult {
    let unterminated = expect_error(&valid_file("#1=X('abc);\n"))?;
    assert!(
        matches!(
            unterminated,
            StepError::UnterminatedString { line: 6, column: 6 }
        ),
        "unexpected error: {unterminated:?}"
    );
    let raw_newline = expect_error(&valid_file("#1=X('a\nb');\n"))?;
    assert!(matches!(
        raw_newline,
        StepError::UnterminatedString { line: 6, column: 6 }
    ));

    let wrong_preamble =
        expect_error("ISO-10303-22;\nHEADER;\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n")?;
    assert!(matches!(
        wrong_preamble,
        StepError::Syntax {
            line: 1,
            expected: "ISO-10303-21",
            ..
        }
    ));

    let missing_data = expect_error("ISO-10303-21;\nHEADER;\nENDSEC;\nEND-ISO-10303-21;\n")?;
    assert!(matches!(
        missing_data,
        StepError::Syntax {
            expected: "DATA",
            ..
        }
    ));

    let trailing = format!("{}junk", valid_file("#1=X();\n"));
    let trailing_error = expect_error(&trailing)?;
    assert!(matches!(
        trailing_error,
        StepError::Syntax {
            line: 9,
            column: 1,
            expected: "end of file"
        }
    ));

    for (body, expected) in [
        ("#1=X(1 2);\n", "',' or ')'"),
        ("#1=X(.lower.);\n", "uppercase enumeration literal"),
        ("#1=X(.UPPER);\n", "'.' ending enumeration literal"),
        ("#1=lower('',());\n", "uppercase entity keyword"),
        ("BOGUS();\n", "'#' data entity or ENDSEC"),
        ("#1=X(1.0) #2=Y();\n", "';'"),
    ] {
        let error = expect_error(&valid_file(body))?;
        assert!(
            matches!(&error, StepError::Syntax { expected: found, .. } if *found == expected),
            "unexpected error for {body:?}: {error:?}"
        );
    }
    Ok(())
}

#[test]
fn complex_instances_and_typed_values_parse_with_exact_counts() -> TestResult {
    let body = concat!(
        "#1=MEASURE(LENGTH_MEASURE(0.001),#2);\n",
        "#2=(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.));\n",
        "#3=(CONTEXT((#2)) WRAP(OUTER(TYPE(2))));\n",
        "#4=TYPED(#1);\n",
    );
    assert_eq!(
        self_check(&valid_file(body))?,
        SelfCheckReport {
            header_entities: 1,
            data_entities: 4,
            references: 3,
            reals: 1,
        }
    );
    Ok(())
}

#[test]
fn complex_and_typed_references_report_their_locations() -> TestResult {
    let complex_line = "#1=(PART((#9)));";
    let complex = valid_file(&format!("{complex_line}\n"));
    let complex_column = complex_line.find("#9").map_or(0, |index| index + 1);
    assert_eq!(complex_column, 11);
    assert!(
        matches!(
            expect_error(&complex)?,
            StepError::UnresolvedReference { id: 9, line: 6, column } if column == complex_column
        ),
        "unexpected complex reference error"
    );

    let typed_line = "#1=X(MEASURE(#9));";
    let typed = valid_file(&format!("{typed_line}\n"));
    let typed_column = typed_line.find("#9").map_or(0, |index| index + 1);
    assert_eq!(typed_column, 14);
    assert!(
        matches!(
            expect_error(&typed)?,
            StepError::UnresolvedReference { id: 9, line: 6, column } if column == typed_column
        ),
        "unexpected typed reference error"
    );

    assert_eq!(
        expect_error(&valid_file("#1=(A());\n#1=(B());\n"))?,
        StepError::DuplicateEntityId {
            id: 1,
            first_line: 6,
            line: 7,
        }
    );
    Ok(())
}

#[test]
fn malformed_complex_and_typed_forms_are_rejected() -> TestResult {
    for (body, expected) in [
        ("#1=();\n", "complex entity part"),
        ("#1=(a());\n", "uppercase entity keyword"),
        ("#1=(A() B);\n", "'('"),
        ("#1=(A()) \n", "';'"),
        ("#1=X(MEASURE);\n", "'('"),
        ("#1=X(lower(1.0));\n", "argument value"),
        ("#1=X(MEASURE());\n", "argument value"),
        ("#1=X(MEASURE(1.0,2.0));\n", "')'"),
        ("#1=X(TYPE(1 2));\n", "')'"),
    ] {
        let error = expect_error(&valid_file(body))?;
        assert!(
            matches!(&error, StepError::Syntax { expected: found, .. } if *found == expected),
            "unexpected error for {body:?}: {error:?}"
        );
    }
    Ok(())
}
