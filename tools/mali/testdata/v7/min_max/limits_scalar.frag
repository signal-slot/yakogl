precision highp float;
varying highp vec4 v_v;
uniform highp vec4 u;
uniform highp vec4 w;
void main() {
    gl_FragColor = u * min(max(w.x, 0.0), 2.0);
}
