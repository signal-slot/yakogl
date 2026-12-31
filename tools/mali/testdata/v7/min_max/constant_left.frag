precision highp float;
varying highp vec4 v_v;
uniform highp vec4 u;
uniform highp vec4 w;
void main() {
    gl_FragColor = max(vec4(2.0), min(u, vec4(1.0)));
}
