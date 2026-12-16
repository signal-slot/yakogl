precision mediump float;
uniform mediump samplerCube u_var[3];
varying mediump vec3 v_dir;

void main (void)
{
    gl_FragColor = textureCube(u_var[1], v_dir);
}
