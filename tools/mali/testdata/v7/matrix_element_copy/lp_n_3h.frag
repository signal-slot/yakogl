precision highp float;
varying highp vec4 vh;
uniform highp mat3 mu;
uniform highp mat3 ma[2];
struct S { float f; highp mat3 m; };
uniform S us;
uniform S ut[2];
uniform int n;
uniform highp float k;
void main() { vec3 w = vh.xyz; mat3 z = mu; for (int i = 0; i < 2; i++) { w += z * vh.xyz; z = ma[n]; } gl_FragColor = vec4(w, 1.0); }
