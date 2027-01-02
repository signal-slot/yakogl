precision mediump float;
varying mediump vec4 vh;
uniform mediump mat3 mu;
uniform mediump mat3 ma[2];
struct S { float f; mediump mat3 m; };
uniform S us;
uniform S ut[2];
uniform int n;
uniform mediump float k;
vec3 f(vec3 x, mat3 r) { r[0] += x; return r[0] * x + r[1]; }
void main() { int j = n; if (vh.z > 0.5) j = 1 - n; vec3 w = vh.xyz; w = f(vh.xyz, ma[j]) + f(w, ma[j]); gl_FragColor = vec4(w, 1.0); }
