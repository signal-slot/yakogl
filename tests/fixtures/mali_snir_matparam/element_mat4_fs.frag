varying mediump float v_vtxOut;

uniform mediump mat4 u_var[3];

mediump float pick (mediump mat4 a) { return a[1].y + a[3].x; }

void main (void)
{
    mediump float result = v_vtxOut;
	result *= pick(u_var[2]);
    gl_FragColor = vec4(result, result, result, 1.0);
}
