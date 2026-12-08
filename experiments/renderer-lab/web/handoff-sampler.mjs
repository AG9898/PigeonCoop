export const durationMs = 2200;
export const scenarios = ['normal', 'stale', 'cancelled', 'superseded'];

export async function createHandoffSampler(bytes) {
  const {instance: {exports}} = await WebAssembly.instantiate(bytes, {});
  const decoder = new TextDecoder();
  return (time, scenario = 'normal', reduced = false) => {
    const index = scenarios.indexOf(scenario);
    if (!Number.isFinite(time) || index < 0 || typeof reduced !== 'boolean') {
      throw new Error('Invalid handoff fixture parameters');
    }
    const cursor = Math.round(Math.max(0, Math.min(durationMs, time)));
    const pointer = exports.sample_handoff(cursor, index, Number(reduced));
    const bytes = new Uint8Array(exports.memory.buffer, pointer, exports.frame_length());
    return JSON.parse(decoder.decode(bytes));
  };
}
