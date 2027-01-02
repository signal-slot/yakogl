precision mediump float;
varying mediump vec4 vh;
uniform mediump mat4 mu;
uniform mediump mat4 ma[2];
struct S { float f; mediump mat4 m; };
uniform S us;
uniform S ut[2];
uniform int n;
uniform mediump float k;
void main() { vec4 w = vh; mat4 z = mu; if (vh.y > 0.5) z = ma[n]; w = z * vh; gl_FragColor = w; }
