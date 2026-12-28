precision mediump float;
varying mediump vec4 v_h;
uniform vec4 ua, ub;
void main() { gl_FragColor = vec4(distance(v_h.xy, vec2(0.5, 0.25))); }
