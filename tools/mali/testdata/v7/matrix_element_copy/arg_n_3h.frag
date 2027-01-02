precision highp float;
varying highp vec4 vh;
uniform highp mat3 mu;
uniform highp mat3 ma[2];
struct S { float f; highp mat3 m; };
uniform S us;
uniform S ut[2];
uniform int n;
uniform highp float k;
vec3 f(mat3 r, vec3 x) { return r * x; }
void main() { vec3 w = vh.xyz; w = f(ma[n], vh.xyz); gl_FragColor = vec4(w, 1.0); }
