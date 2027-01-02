precision highp float;
varying highp vec4 vh;
uniform mediump mat3 mu;
uniform mediump mat3 ma[2];
struct S { float f; mediump mat3 m; };
uniform S us;
uniform S ut[2];
uniform int n;
uniform mediump float k;
void main() { vec3 w = vh.xyz; mat3 z = ma[1]; w = z * vh.xyz; gl_FragColor = vec4(w, 1.0); }
