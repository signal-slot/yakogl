precision highp float;
varying highp vec4 vh;
uniform mediump mat4 mu;
uniform mediump mat4 ma[2];
struct S { float f; mediump mat4 m; };
uniform S us;
uniform S ut[2];
uniform int n;
uniform mediump float k;
vec4 f(mat4 r, vec4 x) { return r * x; }
void main() { vec4 w = vh; w = f(ma[n + 1], vh); gl_FragColor = w; }
