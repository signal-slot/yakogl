precision highp float;
varying highp vec4 v_v;
uniform highp vec4 u;
uniform highp vec4 w;
void main() {
    gl_FragColor = max(min(v_v, vec4(0.5, -1.0, 0.25, 0.5)), 0.0);
}
