precision mediump float;
varying vec2 v_uv;
uniform sampler2D u_tex;
uniform vec2 u_resolution;
uniform vec3 u_params;
uniform float u_time;
float speckle(vec2 cell) {
    float n = mod(cell.x * 7.0 + cell.y * 31.0 + floor(u_time * 24.0) * 5.0, 64.0);
    return fract(n * n * 0.137);
}
void main() {
    vec2 q = (v_uv - 0.5) * vec2(u_resolution.x / u_resolution.y, 1.0);
    float r = length(q);
    vec2 fringe = q * (u_params.z * r);
    vec3 c = texture2D(u_tex, v_uv).rgb;
    c.r = texture2D(u_tex, v_uv + fringe).r;
    c.b = texture2D(u_tex, v_uv - fringe).b;
    c *= 1.0 - smoothstep(u_params.x, u_params.y, r);
    c += vec3(speckle(gl_FragCoord.xy) * 0.06 - 0.03);
    gl_FragColor = vec4(c, 1.0);
}
