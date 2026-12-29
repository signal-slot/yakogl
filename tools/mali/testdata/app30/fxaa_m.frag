precision mediump float;
varying vec2 v_uv;
uniform sampler2D u_image;
uniform vec2 u_texel;
float luma(vec3 c) {
    return dot(c, vec3(0.299, 0.587, 0.114));
}
void main() {
    vec3 mid = texture2D(u_image, v_uv).rgb;
    float n = luma(texture2D(u_image, v_uv + vec2(0.0, -u_texel.y)).rgb);
    float s = luma(texture2D(u_image, v_uv + vec2(0.0, u_texel.y)).rgb);
    float e = luma(texture2D(u_image, v_uv + vec2(u_texel.x, 0.0)).rgb);
    float w = luma(texture2D(u_image, v_uv + vec2(-u_texel.x, 0.0)).rgb);
    float m = luma(mid);
    float low = min(m, min(min(n, s), min(e, w)));
    float high = max(m, max(max(n, s), max(e, w)));
    float range = high - low;
    if (range < max(0.03, high * 0.125)) {
        gl_FragColor = vec4(mid, 1.0);
        return;
    }
    vec2 dir = vec2(n - s, e - w);
    dir = clamp(dir / (min(abs(dir.x), abs(dir.y)) + 0.01), -4.0, 4.0) * u_texel;
    vec3 a = texture2D(u_image, v_uv + dir * 0.25).rgb;
    vec3 b = texture2D(u_image, v_uv - dir * 0.25).rgb;
    gl_FragColor = vec4((a + b) * 0.5, 1.0);
}
