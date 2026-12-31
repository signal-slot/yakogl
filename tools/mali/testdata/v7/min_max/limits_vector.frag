precision highp float;
varying highp vec4 v_v;
uniform highp vec4 u;
uniform highp vec4 w;
void main() {
    gl_FragColor = max(vec4(0.0, 0.25, 0.5, 0.75), min(u * v_v.x, vec4(1.0, 1.5, 2.0, 2.5)));
}
