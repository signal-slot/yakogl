precision mediump float;
struct structType
{
	mediump sampler2D m0;
	mediump samplerCube m1[3];
};
uniform structType u_var;
varying mediump vec3 v_dir;

void main (void)
{
    gl_FragColor = textureCube(u_var.m1[1], v_dir);
}
