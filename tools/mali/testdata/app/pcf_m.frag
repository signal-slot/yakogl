precision mediump float;
varying vec4 v_shadow;
varying vec3 v_normal;
uniform sampler2D u_shadowMap;
uniform vec2 u_texel;
uniform vec3 u_lightDir;
uniform vec4 u_color;
const vec3 PLACES = vec3(1.0, 1.0 / 256.0, 1.0 / 65536.0);
float lit(vec2 at, float depth) {
    float nearest = dot(texture2D(u_shadowMap, at).rgb, PLACES);
    if (nearest < depth) return 0.0;
    return 1.0;
}
float visible(vec4 p) {
    vec3 c = (p.xyz / p.w + 1.0) * 0.5;
    if (any(lessThan(c.xy, vec2(0.0))) || any(greaterThan(c.xy, vec2(1.0)))) return 1.0;
    float n = 0.0;
    for (int i = 0; i < 4; ++i) {
        for (int j = 0; j < 4; ++j) {
            vec2 o = vec2(float(i), float(j)) - 1.5;
            n += lit(c.xy + o * u_texel, c.z - 0.002);
        }
    }
    return n / 16.0;
}
void main() {
    float facing = clamp(dot(normalize(v_normal), u_lightDir), 0.0, 1.0);
    if (facing > 0.0) facing *= visible(v_shadow);
    gl_FragColor = vec4(u_color.rgb * mix(0.25, 1.0, facing), u_color.a);
}
