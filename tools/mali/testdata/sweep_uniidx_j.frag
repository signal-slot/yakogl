/* gl_test case 128 uniidxj's fragment shader, tools/shaders/es100/uniidx_j.frag
 * verbatim: two lanes of a mediump varying beside two lanes of a vec4 array
 * read at a run-time index (tools/mali/deqp_ref.sh --instrument shim, Mesa
 * 26.2.1, docs/notes/mali-sweep-shrink.md). */
precision mediump float;
uniform vec4 fcols[4];
uniform int fidx;
varying vec4 v_color;
void main() {
    gl_FragColor = vec4(v_color.rg, fcols[fidx].ba);
}
