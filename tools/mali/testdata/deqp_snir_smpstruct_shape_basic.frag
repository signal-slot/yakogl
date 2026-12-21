precision mediump float;
struct S
{
    mediump sampler2D a;
    mediump samplerCube b;
};
uniform S u;
varying mediump vec4 v_coords;
void main (void)
{
    gl_FragColor = texture2D(u.a, v_coords.xy) + textureCube(u.b, v_coords.xyz);
}
