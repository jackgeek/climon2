// The Page tests' harness, with each comment that turns the type check off.
// @ts-ignore -- fault: gate/type-check-off
// @ts-expect-error -- fault: gate/type-check-off
// @ts-nocheck -- fault: gate/type-check-off
/* @ts-ignore */ // fault: gate/type-check-off
/* @ts-expect-error */ // fault: gate/type-check-off
/* @ts-nocheck */ // fault: gate/type-check-off
export const b = ["// @ts-ignore", '/* @ts-expect-error */', `
// @ts-nocheck
`];
// Prose may name @ts-ignore, @ts-expect-error and @ts-nocheck.
/* So may a block: @ts-ignore, @ts-expect-error and @ts-nocheck. */
