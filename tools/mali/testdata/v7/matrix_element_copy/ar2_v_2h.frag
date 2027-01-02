precision highp float;
varying highp vec4 vh;
uniform highp mat2 mu;
uniform highp mat2 ma[2];
struct S { float f; highp mat2 m; };
uniform S us;
uniform S ut[2];
uniform int n;
uniform highp float k;
vec2 f(vec2 x, mat2 r) { r[0] += x; return r[0] * x + r[1]; }
void main() { vec2 w = vh.xy; w = f(vh.xy, ma[int(vh.x)]) + f(w, ma[int(vh.x)]); gl_FragColor = vec4(w, 0.0, 1.0); }
