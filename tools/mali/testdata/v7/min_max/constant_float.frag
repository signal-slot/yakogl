precision highp float;
varying highp vec4 v_v;
uniform highp vec4 u;
uniform highp vec4 w;
void main() {
    gl_FragColor = min(max(u, 0.5), 0.25);
}
