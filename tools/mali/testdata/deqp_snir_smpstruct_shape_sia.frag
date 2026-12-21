precision mediump float;
struct S
{
    mediump sampler2D a;
    mediump samplerCube b;
};
uniform S u[2];
varying mediump vec4 v_coords;
void main (void)
{
    mediump vec4 c = texture2D(u[1].a, v_coords.xy);
    c += textureCube(u[0].b, v_coords.xyz);
    c += texture2D(u[0].a, v_coords.yx);
    c += textureCube(u[1].b, v_coords.zyx);
    gl_FragColor = c;
}
