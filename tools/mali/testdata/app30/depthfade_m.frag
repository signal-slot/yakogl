precision mediump float;
varying vec4 v_clip;
varying vec2 v_uv;
uniform sampler2D u_depth;
uniform sampler2D u_smoke;
uniform vec2 u_range;
uniform float u_soft;
float eye_depth(float d) {
    float z = d * 2.0 - 1.0;
    return 2.0 * u_range.x * u_range.y / (u_range.y + u_range.x - z * (u_range.y - u_range.x));
}
void main() {
    vec3 ndc = v_clip.xyz / v_clip.w;
    vec2 at = ndc.xy * 0.5 + 0.5;
    float behind = eye_depth(texture2D(u_depth, at).r);
    float here = eye_depth(ndc.z * 0.5 + 0.5);
    float fade = clamp((behind - here) / u_soft, 0.0, 1.0);
    vec4 c = texture2D(u_smoke, v_uv);
    gl_FragColor = vec4(c.rgb, c.a * fade);
}
