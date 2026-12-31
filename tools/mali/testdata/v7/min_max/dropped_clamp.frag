precision highp float;
varying highp vec4 v_v;
uniform highp vec4 u;
uniform highp vec4 w;
void main() {
    float a = dot(v_v, u);
    gl_FragColor = w * clamp(clamp(a, 0.25, 0.75), 0.0, 1.0);
}
