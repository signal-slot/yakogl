precision mediump float;
varying vec2 v_local;
varying vec4 v_color;
uniform highp vec4 u_rect;
uniform float u_at[6];
uniform vec4 u_stop[6];
uniform int u_stops;
void main() {
    float t = length(v_local / u_rect.zw - 0.5) * 2.0;
    vec4 c = u_stop[0];
    for (int i = 1; i < 6; i++) {
        if (i >= u_stops)
            break;
        float w = clamp((t - u_at[i - 1]) / (u_at[i] - u_at[i - 1]), 0.0, 1.0);
        c = mix(c, u_stop[i], w);
    }
    gl_FragColor = c * v_color.a;
}
