precision highp float;
varying highp vec4 v_v;
uniform highp vec4 u;
uniform highp vec4 w;
void main() {
    gl_FragColor = min(max(v_v, 0.0), vec4(0.5, -1.0, 0.25, 0.5));
}
