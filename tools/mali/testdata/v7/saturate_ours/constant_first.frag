precision highp float;
varying highp vec4 v_v;
uniform highp vec4 u;
uniform highp vec4 w;
void main() {
    gl_FragColor = min(vec4(0.5, 0.25, -0.5, 0.5), max(vec4(0.0), u)) * v_v;
}
