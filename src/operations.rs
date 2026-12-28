use crate::error::MathExecutionError::{self, ImaginaryResult};

use num::{
    bigint::BigInt, pow::Pow, rational::BigRational, traits::Inv, BigUint, Integer, Signed, Zero,
};

/// `BigRational` only seems to support fractional string conversion, but we want to support decimal
/// output as well.
/// We want to display trailing zeros, but in a way such that they are actually significant. We are
/// only going to display them in order to indicate that we are rounding and the number isn't
/// precise. For example:
///   `make_decimal_string(0.01, 10, 5, false) == "0.01"`
///   `make_decimal_string(0.010001, 10, 5, false) == "0.01000"`
pub fn make_decimal_string(
    value: &BigRational,
    radix: u8,
    precision: u8,
    commas: bool,
    upper: bool,
) -> String {
    // We need to split off the negative sign now rather than retaining it in the integer part of
    // the value. Otherwise if the integer portion of the number is `0`, the sign won't get
    // displayed properly. Plus, as a side benefit, we don't have to think about negative modulus.
    let sign_str = if value < &BigRational::zero() {
        "-"
    } else {
        ""
    };
    let radix_power = BigInt::from(radix).pow(precision as u32);
    let multiplied_value = (value * &radix_power).abs();
    let value_precisely_represented = multiplied_value.is_integer();
    let rounded = multiplied_value.round().to_integer();
    let int_value = &rounded / &radix_power;
    let fractional_string = if precision == 0 {
        String::new()
    } else {
        let fractional_value = &rounded % &radix_power;
        let mut fractional_string = format!(
            "{:0>width$}",
            fractional_value.to_str_radix(radix as u32),
            width = precision as usize
        );
        if upper {
            fractional_string.make_ascii_uppercase();
        }
        if value_precisely_represented {
            fractional_string.trim_end_matches('0').to_string()
        } else {
            fractional_string
        }
    };
    let mut int_string = int_value.to_str_radix(radix as u32);
    if upper {
        int_string.make_ascii_uppercase();
    }
    let int_string_commas: String = if commas {
        int_string
            .chars()
            .collect::<Vec<char>>()
            .rchunks(3)
            .rev()
            .map(|s| String::from_iter(s.into_iter()))
            .collect::<Vec<String>>()
            .join(",")
    } else {
        int_string
    };

    if fractional_string.is_empty() {
        format!("{}{}", sign_str, int_string_commas)
    } else {
        format!("{}{}.{}", sign_str, int_string_commas, fractional_string)
    }
}

pub fn exponentiate(
    mut base: BigRational,
    exponent: BigRational,
    precision: u8,
    radix: u8,
) -> Result<BigRational, MathExecutionError> {
    // We ultimately want to compute `base^exponent`.

    // Step 1: Convert `exponent` into `e_sign * e_numerator / e_denomenator`.
    // Then get rid of `e_sign` either converting `base ^ (1 * e_numerator / e_denomenator)` into
    // `base ^ (e_numerator / e_denomenator)` or converting
    // `base ^ (-1 * e_numerator / e_denomenator)` into
    // `(1 / base) ^ (e_numerator / e_denomenator)`
    if exponent.is_negative() {
        base = base.inv();
    }
    let (e_numerator, e_denomenator) = match exponent.into_raw() {
        (num, denom) => (
            num.abs().to_biguint().unwrap(),
            denom.abs().to_biguint().unwrap(),
        ),
    };

    // Step 2: Convert `base ^ (e_numerator / e_denomenator)` to
    // `(base ^ e_numerator)^(1 / e_denomenator)`, then convert that to
    // `sign * radicand ^ (1 / degree)` where `radicand = base ^ e_numerator` and
    // `degree = e_denomenator`.
    let radicand = base.pow(e_numerator);

    // Step 2.1: If `e_denomenator` is `1`, we are already done.
    if e_denomenator == BigUint::from(1u8) {
        return Ok(radicand);
    }

    // Step 2.3: Input validation. This function currently cannot output complex numbers.
    if radicand.is_negative() && e_denomenator.is_even() {
        return Err(ImaginaryResult);
    }

    let sign = BigInt::from(if radicand.is_negative() { -1 } else { 1 });
    let radicand = radicand.abs();
    let degree = e_denomenator;

    // Step 3: Binary search for the correct value of `result`, where
    // `result = radicand ^ (1 / degree)`. This feels like an ugly way to do this, but I think it
    // will result in a simpler fraction than other mechanisms that use more complex math.
    //
    // I don't like the idea of doing a binary search over a non-integer range. It feels messy and
    // full of footguns. So what we are going to do is define in advance the denominator that we
    // are going to end up with, which will be `radix ^ precision`. Then we can search for the
    // integer value of the numerator.

    let result_denomenator = BigInt::from(radix).pow(precision);

    // Step 3.1: Find a good `upper_bound` and `lower_bound`. Start with low ones and work our way
    // up exponentially, allowing us to find the approximate magnitude of the result. We want to
    // start low because the operations are faster with lower numbers and because we are taking an
    // integer root of a number, which is usually going to be closer to zero than the number.
    let mut upper_bound = BigInt::from(1);
    let mut lower_bound = BigInt::from(0);
    // I like the idea of this being `radix` since `result_denominator` will be a multiple of
    // `radix`, but I don't really want it to end up being `2` since we want this stage to be
    // quick.
    let magnitude_multiplier = BigInt::from(if radix < 8 { 8 } else { radix });
    loop {
        let guess = BigRational::new(upper_bound.clone(), result_denomenator.clone());
        let guessed_radicand = guess.pow(&degree);
        if guessed_radicand == radicand {
            // We found the answer exactly. Return it.
            return Ok(BigRational::new(upper_bound, result_denomenator) * sign);
        } else if guessed_radicand > radicand {
            break;
        }
        lower_bound = upper_bound.clone();
        upper_bound *= &magnitude_multiplier;
    }

    // Step 3.2: Begin the actual binary search from here.
    let mut span: BigInt = &upper_bound - &lower_bound;
    let one = BigInt::from(1);
    while span > one {
        let guess_numerator: BigInt = &span / 2 + &lower_bound;
        let guess = BigRational::new(guess_numerator.clone(), result_denomenator.clone());

        // `result = radicand ^ (1 / degree)`. We can check our result be computing
        // `result ^ degree = radicand` and checking the distance from radicand.
        let guessed_radicand = guess.pow(&degree);
        if guessed_radicand == radicand {
            // We found the answer exactly. Return it.
            return Ok(BigRational::new(guess_numerator, result_denomenator) * sign);
        } else if guessed_radicand > radicand {
            // We overshot the correct value, we need to go back down.
            upper_bound = guess_numerator;
        } else { // guessed_radicand < radicand
            lower_bound = guess_numerator;
        }
        span = &upper_bound - &lower_bound;
    }

    // Step 3.3: At this point, the un-rounded result must be in the range
    // `lower_bound < result < lower_bound + 2`. Which means that we want to return `lower_bound`,
    // `lower_bound + 1`, or `lower_bound + 2`.

    // Narrow the range to `lower_bound < result < lower_bound + 1`.
    if lower_bound != upper_bound {
        let guess = BigRational::new(upper_bound.clone(), result_denomenator.clone());
        let guessed_radicand = guess.pow(&degree);
        if guessed_radicand == radicand {
            // We found the answer exactly. Return it.
            return Ok(BigRational::new(upper_bound, result_denomenator) * sign);
        } else if guessed_radicand < radicand {
            lower_bound = upper_bound;
        }
    }

    // Now the result must be between `lower_bound` and `lower_bound + 1`. We just need to figure
    // out which direction to round in. We do this by examining the value in the middle. If it's
    // too high, the correct answer must be between the midpoint and `lower_bound`, so we round to
    // `lower_bound`. If it's too low, the correct answer must be between the midpoint and
    // `lower_bound + 1`, so we round up.
    let guess = BigRational::new((&lower_bound * 2) + 1, &result_denomenator * 2);
    let guessed_radicand = guess.clone().pow(&degree);
    if guessed_radicand == radicand {
        // We found the answer exactly.
        Ok(guess * sign)
    } else if guessed_radicand > radicand {
        // The correct answer is is between `lower_bound` and the midpoint. Round down.
        Ok(BigRational::new(lower_bound, result_denomenator) * sign)
    } else {
        // The correct answer is between the midpoint and `lower_bound + 1`. Round up.
        Ok(BigRational::new(lower_bound + 1, result_denomenator) * sign)
    }
}

#[cfg(test)]
mod operation_tests {
    use crate::{
        operations::make_decimal_string,
        syntax_tree::SyntaxTree,
        token::{ParsedInput, Tokenizer},
        Args,
    };

    fn evaluate_to_string(
        input: &str,
        parse_radix: u8,
        result_radix: u8,
        precision: u8,
        commas: bool,
        upper: bool,
    ) -> String {
        let args = Args {
            radix: parse_radix,
            input: None,
            alternate_screen: false,
            no_db: true,
            convert_to_radix: Some(result_radix),
            precision,
            extra_precision: 0,
            fractional: false,
            commas,
            upper,
        };
        let tokenizer = Tokenizer::new();
        let tokens = match tokenizer.tokenize(input, parse_radix).unwrap() {
            ParsedInput::Tokens(t) => t,
            ParsedInput::Command((_, _)) => panic!(),
        };
        let st = SyntaxTree::new(tokens.into()).unwrap();
        let result = st.execute(None, None, None, &args).unwrap();
        make_decimal_string(&result, result_radix, precision, commas, upper)
    }

    #[test]
    fn decimal_value() {
        let result = evaluate_to_string("1234567890", 10, 10, 5, false, false);
        assert_eq!(result, "1234567890".to_string());
    }

    #[test]
    fn negative_decimal_value() {
        let result = evaluate_to_string("-1234567890", 10, 10, 5, false, false);
        assert_eq!(result, "-1234567890".to_string());
    }

    #[test]
    fn hex_value() {
        let result = evaluate_to_string("-1234567890ABCDEF", 16, 16, 5, false, false);
        assert_eq!(result, "-1234567890abcdef".to_string());
    }

    #[test]
    fn hex_value_upper() {
        let result = evaluate_to_string("-1234567890ABCDEF.12A", 16, 16, 5, false, true);
        assert_eq!(result, "-1234567890ABCDEF.12A".to_string());
    }

    #[test]
    fn precise_small_decimal() {
        let result = evaluate_to_string("0.01", 10, 10, 5, false, false);
        assert_eq!(result, "0.01".to_string());
    }

    #[test]
    fn rounded_small_decimal() {
        let result = evaluate_to_string("0.010001", 10, 10, 5, false, false);
        assert_eq!(result, "0.01000".to_string());
    }

    #[test]
    fn unrounded_small_decimal() {
        let result = evaluate_to_string("0.010001", 10, 10, 6, false, false);
        assert_eq!(result, "0.010001".to_string());
    }

    #[test]
    fn precise_large_decimal() {
        let result = evaluate_to_string("-12345.01", 10, 10, 5, false, false);
        assert_eq!(result, "-12345.01".to_string());
    }

    #[test]
    fn rounded_large_decimal() {
        let result = evaluate_to_string("-12345.010001", 10, 10, 5, false, false);
        assert_eq!(result, "-12345.01000".to_string());
    }

    #[test]
    fn unrounded_large_decimal() {
        let result = evaluate_to_string("-12345.010001", 10, 10, 6, false, false);
        assert_eq!(result, "-12345.010001".to_string());
    }

    #[test]
    fn zero() {
        let result = evaluate_to_string("0", 10, 10, 5, false, false);
        assert_eq!(result, "0".to_string());
    }

    #[test]
    fn commas_1() {
        let result = evaluate_to_string("123456789", 10, 10, 5, true, false);
        assert_eq!(result, "123,456,789".to_string());
    }

    #[test]
    fn commas_2() {
        let result = evaluate_to_string("1234567890", 10, 10, 5, true, false);
        assert_eq!(result, "1,234,567,890".to_string());
    }

    #[test]
    fn commas_3() {
        let result = evaluate_to_string("12345678901", 10, 10, 5, true, false);
        assert_eq!(result, "12,345,678,901".to_string());
    }

    #[test]
    fn round_down() {
        let result = evaluate_to_string("0.0000049", 10, 10, 5, false, false);
        assert_eq!(result, "0.00000".to_string());
    }

    #[test]
    fn round_up() {
        let result = evaluate_to_string("0.000005", 10, 10, 5, false, false);
        assert_eq!(result, "0.00001".to_string());
    }

    #[test]
    fn no_precision_zero() {
        let result = evaluate_to_string("0.1", 10, 10, 0, false, false);
        assert_eq!(result, "0".to_string());
    }

    #[test]
    fn no_precision_positive() {
        let result = evaluate_to_string("1.1", 10, 10, 0, false, false);
        assert_eq!(result, "1".to_string());
    }

    #[test]
    fn no_precision_negative() {
        let result = evaluate_to_string("-1.1", 10, 10, 0, false, false);
        assert_eq!(result, "-1".to_string());
    }

    #[test]
    fn root_integer_result_1() {
        let result = evaluate_to_string("100^(1/2)", 10, 10, 10, false, false);
        assert_eq!(result, "10".to_string());
    }

    #[test]
    fn root_integer_result_2() {
        let result = evaluate_to_string("59049^(1/10)", 10, 10, 10, false, false);
        assert_eq!(result, "3".to_string());
    }

    #[test]
    fn exponentiate_integer_result_1() {
        let result = evaluate_to_string("9^10", 10, 10, 10, false, false);
        assert_eq!(result, "3486784401".to_string());
    }

    #[test]
    fn exponentiate_integer_result_2() {
        let result = evaluate_to_string("-3^9", 10, 10, 10, false, false);
        assert_eq!(result, "-19683".to_string());
    }

    #[test]
    fn exponentiate_integer_result_3() {
        let result = evaluate_to_string("-3^10", 10, 10, 10, false, false);
        assert_eq!(result, "59049".to_string());
    }

    #[test]
    fn exponentiate_fractional_result_1() {
        let result = evaluate_to_string("2^(1/2)", 10, 10, 10, false, false);
        assert_eq!(result, "1.4142135624".to_string());
    }

    #[test]
    fn exponentiate_fractional_result_2() {
        let result = evaluate_to_string("-2^(1/3)", 10, 10, 10, false, false);
        assert_eq!(result, "-1.2599210499".to_string());
    }

    #[test]
    fn exponentiate_fractional_result_3() {
        let result = evaluate_to_string("-100^(7/3)", 10, 10, 10, false, false);
        assert_eq!(result, "-46415.8883361278".to_string());
    }

    #[test]
    fn exponentiate_fractional_result_4() {
        let result = evaluate_to_string("-10^(7/9)", 10, 10, 10, false, false);
        assert_eq!(result, "-5.9948425032".to_string());
    }

    #[test]
    fn exponentiate_by_zero() {
        let result = evaluate_to_string("-100^0", 10, 10, 10, false, false);
        assert_eq!(result, "1".to_string());
    }

    #[test]
    fn exponentiate_zero() {
        let result = evaluate_to_string("0^2", 10, 10, 10, false, false);
        assert_eq!(result, "0".to_string());
    }

    #[test]
    fn exponentiate_zero_by_zero() {
        let result = evaluate_to_string("0^0", 10, 10, 10, false, false);
        assert_eq!(result, "1".to_string());
    }

    #[test]
    fn exponentiate_by_negative() {
        let result = evaluate_to_string("10^-2", 10, 10, 10, false, false);
        assert_eq!(result, "0.01".to_string());
    }

    #[test]
    fn exponentiate_one() {
        let result = evaluate_to_string("1^(999/998)", 10, 10, 10, false, false);
        assert_eq!(result, "1".to_string());
    }
}
