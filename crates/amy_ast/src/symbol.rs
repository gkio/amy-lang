//! The words and signs that the language is written with.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sym {
    // Keywords. `match` is reserved but not implemented yet.
    As, Break, Case, Catch, Const, Continue, Default, Else, Enum, Export, False, For, Function, If,
    Import, Instanceof, Let, Match, New, Null, Return, Struct, Switch, This, Throw, True, Try, Unsafe,
    While,
    // Punctuation.
    Bang, NotEq, Percent, PercentEq, Amp, AmpEq, AndAnd, LParen, RParen, Star, StarEq, Plus,
    PlusEq, PlusPlus, Comma, Minus, MinusEq, MinusMinus, Dot, Ellipsis, Slash, SlashEq, Colon, Semi, Lt, Le,
    Shl, ShlEq, Eq, EqEq, Arrow, Gt, Ge, Question, Coalesce, LBracket, RBracket, Caret, CaretEq,
    LBrace, RBrace, Pipe, PipeEq, OrOr, Tilde,
}

use Sym::*;

pub const KEYWORDS: &[(&str, Sym)] = &[
    ("as", As), ("break", Break), ("case", Case), ("catch", Catch), ("const", Const),
    ("continue", Continue), ("default", Default), ("else", Else), ("enum", Enum), ("export", Export),
    ("false", False), ("for", For), ("function", Function), ("if", If), ("import", Import),
    ("instanceof", Instanceof), ("let", Let), ("match", Match), ("new", New), ("null", Null),
    ("return", Return), ("struct", Struct), ("switch", Switch), ("this", This), ("throw", Throw),
    ("true", True), ("try", Try), ("unsafe", Unsafe), ("while", While),
];

/// Grouped by first byte, longest first within a group. `>>` is never one token: `Map<K, V[]>>`
/// must close two generics, so the parser joins adjacent `>` into a shift.
pub const PUNCT: &[(&str, Sym)] = &[
    ("!==", NotEq), ("!=", NotEq), ("!", Bang),
    ("%=", PercentEq), ("%", Percent),
    ("&&", AndAnd), ("&=", AmpEq), ("&", Amp),
    ("(", LParen), (")", RParen),
    ("*=", StarEq), ("*", Star),
    ("++", PlusPlus), ("+=", PlusEq), ("+", Plus),
    (",", Comma),
    ("--", MinusMinus), ("-=", MinusEq), ("-", Minus),
    ("...", Ellipsis), (".", Dot),
    ("/=", SlashEq), ("/", Slash),
    (":", Colon), (";", Semi),
    ("<<=", ShlEq), ("<<", Shl), ("<=", Le), ("<", Lt),
    ("===", EqEq), ("==", EqEq), ("=>", Arrow), ("=", Eq),
    (">=", Ge), (">", Gt),
    ("??", Coalesce), ("?", Question),
    ("[", LBracket), ("]", RBracket),
    ("^=", CaretEq), ("^", Caret),
    ("{", LBrace),
    ("||", OrOr), ("|=", PipeEq), ("|", Pipe),
    ("}", RBrace), ("~", Tilde),
];

impl Sym {
    pub fn is_keyword(self) -> bool {
        self as u8 <= While as u8
    }

    pub fn text(self) -> &'static str {
        // Reversed, so `===` is reported as the plain `==`.
        KEYWORDS.iter().chain(PUNCT).rev().find(|(_, s)| *s == self).unwrap().0
    }
}

/// The default of a parameter that no call can give: the compiler fills in the place of the call.
pub const CALLER: &str = "__caller";

/// What the name of the type of a shared variable starts with, if nobody wrote that type.
pub const TYPE_OF: &str = "typeof ";
