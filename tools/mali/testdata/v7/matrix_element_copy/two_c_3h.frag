precision highp float;
varying highp vec4 vh;
uniform highp mat3 mu;
uniform highp mat3 ma[2];
struct S { float f; highp mat3 m; };
uniform S us;
uniform S ut[2];
uniform int n;
uniform highp float k;
void main() { vec3 w = vh.xyz; mat3 z = ma[1]; z = z * k; w = vh.xyz * z + z[0]; gl_FragColor = vec4(w, 1.0); }
