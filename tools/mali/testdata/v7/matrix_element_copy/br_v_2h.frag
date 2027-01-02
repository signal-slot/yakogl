precision highp float;
varying highp vec4 vh;
uniform highp mat2 mu;
uniform highp mat2 ma[2];
struct S { float f; highp mat2 m; };
uniform S us;
uniform S ut[2];
uniform int n;
uniform highp float k;
void main() { vec2 w = vh.xy; mat2 z = mu; if (vh.y > 0.5) z = ma[int(vh.x)]; w = z * vh.xy; gl_FragColor = vec4(w, 0.0, 1.0); }
