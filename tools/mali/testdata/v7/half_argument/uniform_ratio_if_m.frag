precision mediump float;
varying highp vec4 vh; varying mediump vec4 vm;
struct S { mediump vec3 v; mediump float k; };
uniform mediump vec3 um; uniform mediump vec4 um4; uniform mediump vec3 ua[4]; uniform mediump float k; uniform mediump float ka[4]; uniform mediump mat3 m; uniform S st; uniform lowp vec3 ul; uniform mediump int n;
uniform highp vec3 uh; uniform highp float kh; uniform sampler2D s;
highp vec3 f2(highp vec3 p) { if (p.x > 0.5) { return p.yzx; } return p * 2.0; }
void main() { if (refract(vh.xyz, uh, k).x > vh.w) { gl_FragColor = vec4(1.0); } else { gl_FragColor = vec4(vh.xyz, 0.5); } }
