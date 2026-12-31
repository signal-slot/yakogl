precision highp float;
varying highp vec4 v_v;
uniform highp vec4 u;
uniform highp vec4 w;
void main() {
    float a = dot(v_v, u);
    gl_FragColor = u * clamp(min(a, w.y), 0.0, 1.0);
}
