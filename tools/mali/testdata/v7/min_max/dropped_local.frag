precision highp float;
varying highp vec4 v_v;
uniform highp vec4 u;
uniform highp vec4 w;
void main() {
    float t = clamp(v_v.w, -8.0, 8.0);
    vec4 r = u * v_v;
    r.y = r.y + clamp(t, -8.0, 8.0);
    gl_FragColor = r * w;
}
