precision mediump float;
varying vec4 v;
uniform highp mat4 k;
uniform mediump vec4 u;
uniform mediump mat2 h;
void main() {
    highp vec4 a = k * u;
    vec2 b = h * v.xy;
    gl_FragColor = a + vec4(b, h * u.xy);
}
