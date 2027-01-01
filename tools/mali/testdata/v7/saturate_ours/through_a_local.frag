precision highp float;
varying highp vec4 v_v;
uniform highp vec4 u;
uniform highp vec4 w;
void main() {
    vec4 t = min(u, 1.0);
    gl_FragColor = max(t, vec4(0.25, 0.5, 0.75, 1.5)) + v_v;
}
