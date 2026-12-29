precision mediump float;
varying highp vec4 v_h;
uniform vec4 ua, ub;
void main() { vec3 c = vec3(0.0); if (v_h.xyz.y > 0.1) { c = refract(v_h.xyz, ua.xyz, ub.w); } gl_FragColor = vec4(c, 1.0); }
