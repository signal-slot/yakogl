/* gl_test case 128 uniidxj's fragment shader, tools/shaders/es100/uniidx_j.frag
 * (two lanes of a mediump varying beside two lanes of a vec4 uniform array
 * element read at a uniform int): PASS on the NanoPC-T6 until 1a22bd38,
 * REFUSED compile at d9efa418 (tools/cts/log/2026-11-26-t6-sweep-d9efa418).
 * tools/mali/drm_shim_ref.sh run (no --uniform-values: gl_ref.py refuses
 * them for an int uniform), Mesa 26.2.1; the pair's vertex shader is
 * sweep128_uniidxj.vert (docs/notes/mali-sweep-shrink.md). */
precision mediump float;
uniform vec4 fcols[4];
uniform int fidx;
varying vec4 v_color;
void main() {
    gl_FragColor = vec4(v_color.rg, fcols[fidx].ba);
}
