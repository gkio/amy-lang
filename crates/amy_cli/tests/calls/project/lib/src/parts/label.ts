export function label(text: string | (() => string)): (() => string) { return () => typeof text === "string" ? text : text() }
