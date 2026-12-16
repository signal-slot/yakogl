precision mediump float;
uniform mediump sampler2D u_tex;
uniform mediump samplerCube u_var[3];
varying mediump vec3 v_dir;

void main (void)
{
    gl_FragColor = textureCube(u_var[2], v_dir, 1.0);
}
